{
  description = "Conarlint: three golden-tested Python checks";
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
        version = "0.1.0";
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        HOONARQUBE_BIN = "${engine}/bin/hoonarqube";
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
      reference = pkgs.runCommand "sonar-python-golden-reference.json" {} ''
        ln -s ${./goldens} goldens
        ${pkgs.jdk21}/bin/javac -proc:none -cp '${classpath}' -d . ${./tests/oracle/Oracle.java}
        ${pkgs.jdk21}/bin/java -cp '.:${classpath}' Oracle > $out
      '';
    in {
      packages.${system} = { default = conarlint; inherit reference; };
      checks.${system} = {
        roadmap = pkgs.runCommand "conarlint-roadmap-check" {} ''
          ${pkgs.jq}/bin/jq -se -f ${./tests/roadmap.jq} ${./community-rules.json} ${./goldens/expected.json} ${./docs/roadmap.json} > $out
        '';
        release = pkgs.runCommand "conarlint-release-tests" {} ''
          ${pkgs.python3}/bin/python -I ${./tests/release.py} ${conarlint}/bin/conarlint ${./goldens}
          touch $out
        '';
        oracle = pkgs.runCommand "sonar-python-golden-oracle" {} ''
          diff -u ${./goldens/expected.json} ${reference}
          touch $out
        '';
      };
    };
}
