{
  lib,
  buildRustApp,
  makeBinaryWrapper,
  sbsigntool,
  util-linux,
  systemd,
  stub,
}:

buildRustApp {
  pname = "lzbt-systemd";
  src = lib.sourceFilesBySuffices ../../rust/tool [
    ".rs"
    ".toml"
    ".lock"
    # Test fixtures
    ".pem"
    ".key"
  ];
  packageArgs = {
    nativeBuildInputs = [
      makeBinaryWrapper
    ];

    nativeCheckInputs = [
      sbsigntool
    ];

    env.TEST_SYSTEMD = systemd;

    postInstall =
      let
        path = lib.makeBinPath [
          sbsigntool
          systemd
          util-linux
        ];
      in
      ''
        makeWrapper $out/bin/lzbt-systemd $out/bin/lzbt \
          --prefix PATH : ${path} \
          --set LANZABOOTE_STUB ${stub}/bin/lanzaboote_stub.efi
      '';

    meta.mainProgram = "lzbt";
  };
}
