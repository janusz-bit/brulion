# Pinned Blood v0.0.28 compiler toolchain (https://github.com/anomalyco/blood/releases/tag/v0.0.28)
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
  version = "0.0.28";
  # Exact commit referenced by blood/package.lock (refs/tags/v0.0.28).
  sourceRev = "c3b7430d145ebedb7248e0b92a86780d14c8c211";

  sources = {
    x86_64-linux = {
      url = "https://github.com/anomalyco/blood/releases/download/v${version}/blood-${version}-linux-x86_64.tar.gz";
      # Official SHA256SUMS.txt: 6722f48ec0407017595c0539682077132385607710f1657e3766884a6483365b
      hash = "sha256-ZyL0jsBAcBdZXAU5aCB3EyOFYHcQ8WV+N2aISmSDNls=";
    };
    aarch64-linux = {
      url = "https://github.com/anomalyco/blood/releases/download/v${version}/blood-${version}-linux-arm64.tar.gz";
      # Official SHA256SUMS.txt: 657610f36a2c0b04148a651f2f1308f58ef304e11f2991a4b7e0ad2207db1bce
      hash = "sha256-ZXYQ82osCwQUimUfLxMI9Y7zBOEfKZGkt+CtIgfbG84=";
    };
  };

  inherit (stdenv.hostPlatform) system;
  srcInfo =
    sources.${system} or (throw "blood-toolchain ${version}: unsupported Linux system '${system}'");

  # Official Blood v0.0.28 repository tree used to stage blood/package.lock dependencies offline
  # into BLOOD_PKG_CACHE without network access.
  packagesSrc = fetchFromGitHub {
    owner = "anomalyco";
    repo = "blood";
    rev = sourceRev;
    hash = "sha256-zrrGGLIhVESmj6Yd/4zyQJtJrrpoHn4gO2+DwNsaMEE=";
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
