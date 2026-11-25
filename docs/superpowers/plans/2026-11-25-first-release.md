# First release: Python profile

- Run the released Sonar Python checks on six original fixtures; record their findings unchanged.
- Package the pinned Rust engine. Scan only Python sources and publish only the three tested primary findings, with relative paths.
- Compare rule-isolated and combined repository scans to the same oracle; release only after `nix flake check` and `nix run` pass.
