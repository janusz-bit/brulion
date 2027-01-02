# Pinned Blood v0.0.30 compiler toolchain (https://github.com/anomalyco/blood/releases/tag/v0.0.30)
# for pure offline Nix builds of libbrulion_blood.so.
#
# Fetches the official release tarball verified against SHA256SUMS.txt, patches only the ELF
# executables (blood, blood-dev) so the content-addressed std-store/ stays bit-for-bit pristine,
# and wraps bin/blood with BLOOD_STD_STORE and BLOOD_TOOLCHAIN=local so compilation runs offline
# inside the Nix sandbox without attempting toolchain switches or network downloads.
{
  lib,
  stdenv,
  fetchurl,
  fetchFromGitHub,
  autoPatchelfHook,
  makeWrapper,
  clang,
}:

let
  version = "0.0.30";
  # Exact commit referenced by blood/package.lock (refs/tags/v0.0.30).
  sourceRev = "c28f09053cb2fdabfd3bd6ee6aa8222ad3614309";

  sources = {
    x86_64-linux = {
      url = "https://github.com/anomalyco/blood/releases/download/v${version}/blood-${version}-linux-x86_64.tar.gz";
      # Official SHA256SUMS.txt: 634709a5df3dcea0b6922ad6d48c426cfe92987f1457c4a13e678ab4915cf1ab
      hash = "sha256-Y0cJpd89zqC2kirW1IxCbP6SmH8UV8ShPmeKtJFc8as=";
    };
    aarch64-linux = {
      url = "https://github.com/anomalyco/blood/releases/download/v${version}/blood-${version}-linux-arm64.tar.gz";
      # Official SHA256SUMS.txt: db755c912a1de54152ba1cb7bebcc0cf7266356416df4f29e650df3bae96a387
      hash = "sha256-23VckSod5UFSuhy3vrzAz3JmNWQW308p5lDfO66Wo4c=";
    };
  };

  inherit (stdenv.hostPlatform) system;
  srcInfo =
    sources.${system} or (throw "blood-toolchain ${version}: unsupported Linux system '${system}'");

  # Official Blood v0.0.30 repository tree used to stage blood/package.lock dependencies offline
  # into BLOOD_PKG_CACHE without network access.
  packagesSrc = fetchFromGitHub {
    owner = "anomalyco";
    repo = "blood";
    rev = sourceRev;
    hash = "sha256-mNEDNGkjpdnr6GSf2+1aE/WUVuHYuYtnAm8KtZ4uTrk=";
  };
in
stdenv.mkDerivation {
  pname = "blood-toolchain";
  inherit version;

  src = fetchurl {
    inherit (srcInfo) url hash;
  };

  dontUnpack = true;
  # Preserve upstream prebuilt compiler binaries and content-addressed std-store/ archives.
  dontStrip = true;
  # Patch only the compiler executables explicitly in postFixup so std-store/ stays bit-for-bit
  # identical to upstream (avoiding any K2 digest mismatch on std-store artifacts).
  dontAutoPatchelf = true;

  nativeBuildInputs = [
    autoPatchelfHook
    makeWrapper
  ];

  buildInputs = [
    stdenv.cc.cc.lib
  ];

  installPhase = ''
    runHook preInstall
    mkdir -p "$out/libexec/blood" "$out/bin"
    tar -xzf "$src" -C "$out/libexec/blood"
    test -x "$out/libexec/blood/blood"
    test -f "$out/libexec/blood/std-store/sysroot.k2"

    makeWrapper "$out/libexec/blood/blood" "$out/bin/blood" \
      --set-default BLOOD_STD_STORE "$out/libexec/blood/std-store" \
      --set-default BLOOD_TOOLCHAIN local \
      --set-default BLOOD_CC "${clang}/bin/clang" \
      --suffix PATH : "${lib.makeBinPath [ clang ]}"

    if [ -x "$out/libexec/blood/blood-dev" ]; then
      makeWrapper "$out/libexec/blood/blood-dev" "$out/bin/blood-dev" \
        --set-default BLOOD_STD_STORE "$out/libexec/blood/std-store" \
        --set-default BLOOD_TOOLCHAIN local \
        --set-default BLOOD_CC "${clang}/bin/clang" \
        --suffix PATH : "${lib.makeBinPath [ clang ]}"
    fi
    runHook postInstall
  '';

  postFixup = ''
    autoPatchelf "$out/libexec/blood/blood"
    if [ -x "$out/libexec/blood/blood-dev" ]; then
      autoPatchelf "$out/libexec/blood/blood-dev"
    fi
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    export HOME="$TMPDIR"
    version_out="$("$out/bin/blood" --version)"
    echo "$version_out"
    grep -qF "blood ${version}" <<<"$version_out"
    runHook postInstallCheck
  '';

  passthru = {
    inherit sourceRev packagesSrc;
  };

  meta = {
    description = "Blood compiler toolchain (v${version}) for pure offline Nix builds";
    homepage = "https://github.com/anomalyco/blood";
    license = lib.licenses.mit;
    mainProgram = "blood";
    platforms = builtins.attrNames sources;
  };
}
