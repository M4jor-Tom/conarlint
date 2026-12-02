{
  description = "Conarlint: golden-tested Python, JavaScript and TypeScript checks";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/d5cc6833999746cffdfe0598f7bc801a57b887a9";

  outputs = { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      # The dispatcher passes explicit files. Oxlint 1.91's minified-name heuristic
      # otherwise drops even walk roots, independently of --no-ignore.
      oxlint = pkgs.oxlint.overrideAttrs (old: {
        postPatch = (old.postPatch or "") + ''
          substituteInPlace apps/oxlint/src/walk.rs \
            --replace-fail 'if [".min.", "-min.", "_min."]' 'if dir_entry.depth() != 0 && [".min.", "-min.", "_min."]'
        '';
      });
      conarlint = pkgs.rustPlatform.buildRustPackage {
        pname = "conarlint";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./oxlint.json ./src ./docs/annex.toml ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        FUNCTION_LINES_PLUGIN = "${./adapters/function-lines.js}";
        PYTHON_BIN = "${pkgs.python3}/bin/python3";
        OXLINT_BIN = "${oxlint}/bin/oxlint";
        SONARPYTHON_BIN = pkgs.writeShellScript "sonarpython" ''
          exec ${pkgs.jdk21}/bin/java -cp '${pythonClasses}:${classpath}' SonarPython
        '';
        SONARJS_BIN = pkgs.writeShellScript "sonarjs" ''
          exec ${pkgs.python3}/bin/python -I ${./adapters/sonarjs.py} ${jsBundle} ${pkgs.nodejs_24}/bin/node ${pkgs.grpcurl}/bin/grpcurl
        '';
        meta.mainProgram = "conarlint";
      };
      jar = group: name: version: sha256: pkgs.fetchurl {
        url = "https://repo.maven.apache.org/maven2/${group}/${name}/${version}/${name}-${version}.jar";
        inherit sha256;
      };
      classpath = pkgs.lib.concatStringsSep ":" [
        (jar "org/sonarsource/python" "sonar-python-plugin" "5.33.0.48743" "80a4c80a7edb00d5e76f40094f1737736afdabfc2d1d7aeae67233f9c1f43cd6")
        (jar "org/sonarsource/api/plugin" "sonar-plugin-api" "14.2.0.5584" "a4a54e1781759f647ffbfbbb0cebaa833243ff36e7da244c181825469cd5d645")
        (jar "org/slf4j" "slf4j-api" "2.0.18" "44508fd1576500688c790b190acdd16fec4f8c79a3e0b900afd70503cf055f55")
      ];
      sonarJS = jar "org/sonarsource/javascript" "sonar-javascript-plugin" "14.6.0.46571" "sha256-h9HnT+yp7hP/2QkPj0Uk1I7A3nOen9hHsIBDCurhJow=";
      pythonChecksSource = pkgs.fetchurl {
        url = "https://repo.maven.apache.org/maven2/org/sonarsource/python/python-checks/5.33.0.48743/python-checks-5.33.0.48743-sources.jar";
        sha256 = "07b0bdc00ac327d1ae00c49215e9f5621984be7baf773f910b75239294c1e804";
      };
      pythonClasses = pkgs.runCommand "sonarpython-adapter" { nativeBuildInputs = [ pkgs.unzip pkgs.jdk21 ]; } ''
        mkdir -p $out
        # Keep the pinned statement classification and ellipsis exception exactly.
        # Compile a separate adapter check; do not shadow the upstream fixed-limit class.
        src=ConfigurableStatementsPerLine.java
        unzip -p ${pythonChecksSource} org/sonar/python/checks/OneStatementPerLineCheck.java > $src
        substituteInPlace $src \
          --replace-fail OneStatementPerLineCheck ConfigurableStatementsPerLine \
          --replace-fail 'public static final String CHECK_KEY' 'private final int max;
            public ConfigurableStatementsPerLine(int max) { this.max = max; }
            public static final String CHECK_KEY' \
          --replace-fail 'get() > 1' 'get() > max' \
          --replace-fail '"At most one statement is allowed' '"At most " + (max == 1 ? "one statement is" : max + " statements are") + " allowed'
        javac -proc:none -cp '${classpath}' -d $out $src ${./adapters/SonarPython.java}
      '';
      jsBundle = pkgs.runCommand "sonarjs-adapter" { nativeBuildInputs = [ pkgs.unzip pkgs.jdk21 ]; } ''
        set -o pipefail
        mkdir -p $out
        unzip -p ${sonarJS} sonarjs-1.0.0.tgz | tar xz -C $out
        # Do not let ESLint file pragmas turn on unselected checks or replace policy arguments.
        # The bridge's JS/TS minification filter has no request flag; scan the dispatcher's files.
        substituteInPlace $out/package/bin/server.cjs \
          --replace-fail 'allowInlineConfig:!0,getRule:' 'allowInlineConfig:!1,getRule:' \
          --replace-fail '&&IMi(e,t)&&u8u(e,t,i)' '&&u8u(e,t,i)'
        unzip -p ${sonarJS} grpc/src/proto/analyze-project.proto > $out/analyze-project.proto
        javac -proc:none -cp '${sonarJS}:${classpath}' -d . ${./adapters/SonarJsRules.java}
        java -cp '.:${sonarJS}:${classpath}' SonarJsRules > $out/rules.json
      '';
      fixtures = pkgs.lib.fileset.toSource {
        root = ./goldens;
        fileset = pkgs.lib.fileset.fileFilter (f: !f.hasExt "json") ./goldens;
      };
      engineRules = pkgs.runCommand "conarlint-engine-rules.json" {} ''
        cp -r ${fixtures} goldens
        ${conarlint}/bin/conarlint --engine-rules . > $out
      '';
      reference = pkgs.runCommand "conarlint-golden-reference.json" {} ''
        cp -r ${fixtures} goldens
        ${conarlint}/bin/conarlint . > $out
      '';
      nextTask = pkgs.writeShellApplication {
        name = "next-task";
        runtimeInputs = [ pkgs.jq pkgs.nix ];
        text = ''exec ${pkgs.python3}/bin/python3 -B tools/next-task.py "$@"'';
      };
    in {
      devShells.${system}.default = pkgs.mkShellNoCC { packages = [ nextTask ]; };
      packages.${system} = {
        default = conarlint;
        inherit reference engineRules;
        check-roadmap = pkgs.writeShellApplication {
          name = "check-roadmap";
          runtimeInputs = [ pkgs.gitMinimal pkgs.nix pkgs.jq pkgs.python3 ];
          text = builtins.readFile ./tests/check-roadmap.sh;
        };
      };
      checks.${system} = {
        self-scan = pkgs.runCommand "conarlint-self-scan" {} ''
          ${conarlint}/bin/conarlint ${./.} > "$out"
          ${pkgs.jq}/bin/jq -e '. == [] or error(tojson)' "$out" >/dev/null
        '';
        roadmap = pkgs.runCommand "conarlint-registry-check" {
          nativeBuildInputs = [ nextTask conarlint pkgs.jq (pkgs.python3.withPackages (ps: [ ps.jsonschema ])) ];
          CONARLINT_BIN = "${conarlint}/bin/conarlint";
          CONARLINT_ENGINE_RULES = engineRules;
          CONARLINT_REFERENCE = reference;
        } ''
          set -o pipefail
          cd ${./.}
          python -B -m tests.registry
          python tests/next-task.py docs/next-task.jq
          python tools/registry.py | jq -ef docs/next-task.jq >/dev/null
          next-task --state needs_goldens --count 2 | awk 'NR == 1 && !/^STATE +RULE +NEXT ACTION$/ {exit 1} NR > 1 && $1 != "needs_goldens" {exit 1} END {if (NR != 3) exit 1}'
          python tests/formats.py .
          touch $out
        '';
        settings = pkgs.runCommand "conarlint-packaged-settings-tests" {} ''
          for suite in ${./tests/settings.py} ${./tests/providers.py} ${./tests/metrics.py} ${./tests/coverage.py}; do
            ${pkgs.python3}/bin/python -I "$suite" ${conarlint}/bin/conarlint
          done
          touch $out
        '';
        release = pkgs.runCommand "conarlint-release-tests" {} ''
          ${pkgs.python3}/bin/python -I ${./tests/release.py} ${conarlint}/bin/conarlint ${./goldens}
          touch $out
        '';
        oracle = pkgs.runCommand "sonar-golden-oracle" {} ''
          diff -u ${./goldens/all.json} ${reference}
          touch $out
        '';
      };
    };
}
