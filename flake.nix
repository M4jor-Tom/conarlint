{
  description = "Conarlint: golden-tested Python, JavaScript and TypeScript checks";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/d5cc6833999746cffdfe0598f7bc801a57b887a9";

  outputs = { nixpkgs, ... }:
    let
      # Upstream v0.11.1 distributes its Rust CLI for this platform.
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      engine = pkgs.stdenv.mkDerivation rec {
        pname = "hoonarqube";
        version = "0.11.1";
        src = pkgs.fetchurl {
          url = "https://github.com/openhoo/hoonarqube/releases/download/v${version}/${pname}-${version}-x86_64-unknown-linux-gnu.tar.gz";
          hash = "sha256-7dPWz4cc5M/wT+yHkBD4tpRUN+n7VxQzC64kvq7XR5M=";
        };
        nativeBuildInputs = [ pkgs.autoPatchelfHook ];
        buildInputs = [ pkgs.stdenv.cc.cc.lib ];
        installPhase = ''
          install -Dm755 hoonarqube $out/bin/hoonarqube
          install -Dm644 LICENSE $out/share/licenses/hoonarqube/LICENSE
        '';
      };
      conarlint = pkgs.rustPlatform.buildRustPackage {
        pname = "conarlint";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        HOONARQUBE_BIN = "${engine}/bin/hoonarqube";
        OXLINT_BIN = "${pkgs.oxlint}/bin/oxlint";
        TSGOLINT_BIN = "${pkgs.tsgolint}/bin/tsgolint";
        OXLINT_CONFIG = "${./oxlint.json}";
        SONARPYTHON_RULES = "${pythonClasses}/rules.json";
        SONARJS_RULES = "${jsBundle}/rules.json";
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
      pythonClasses = pkgs.runCommand "sonarpython-adapter" {} ''
        mkdir -p $out
        ${pkgs.jdk21}/bin/javac -proc:none -cp '${classpath}' -d $out ${./adapters/SonarPython.java}
        ${pkgs.jdk21}/bin/java -cp "$out:${classpath}" SonarPython --rules > $out/rules.json
      '';
      jsBundle = pkgs.runCommand "sonarjs-adapter" { nativeBuildInputs = [ pkgs.unzip pkgs.jdk21 ]; } ''
        set -o pipefail
        mkdir -p $out
        unzip -p ${sonarJS} sonarjs-1.0.0.tgz | tar xz -C $out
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
