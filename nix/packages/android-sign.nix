# `nix run .#brulion-android-sign -- <apk|aab> [options]`: signs an Android package of the Tauri v2
# app — what scripts/tauri-android-build.sh puts into dist-android-tauri/, or an unsigned APK/AAB
# of its Gradle project — with the release key or, with --play, Google Play's upload key, at run
# time: keystores and passwords never enter the Nix store. It reads that script's signing variables
# (PLAY_UPLOAD_KEYSTORE_*, ANDROID_KEYSTORE_*, QT_ANDROID_KEYSTORE_*) in that script's order;
# tests/scripts/tst_android_sign.sh keeps the two in step. Runs on any Linux (apksigner from
# nixpkgs is Java), so it also signs on the machine that keeps the key.
{
  lib,
  writeShellApplication,
  apksigner,
  jdk21_headless,
  python3,
  coreutils,
  findutils,
  gnugrep,
  gnused,
}:

let
  # Checks the zip alignment Android needs (what `zipalign -c -P 16 4` checks): uncompressed
  # entries start at 4-byte boundaries, uncompressed native libraries at 16 KB (Android 15+
  # devices with 16 KB memory pages).
  checkAlignment = builtins.toFile "check-apk-alignment.py" ''
    import struct, sys, zipfile
    bad = []
    with open(sys.argv[1], "rb") as raw, zipfile.ZipFile(raw) as apk:
        for info in apk.infolist():
            if info.compress_type != zipfile.ZIP_STORED or info.is_dir():
                continue
            raw.seek(info.header_offset)
            header = raw.read(30)
            name_length, extra_length = struct.unpack("<HH", header[26:30])
            offset = info.header_offset + 30 + name_length + extra_length
            need = 16384 if info.filename.endswith(".so") else 4
            if offset % need:
                bad.append(f"{info.filename} at {offset} (needs {need})")
    if bad:
        sys.exit("not aligned: " + ", ".join(bad))
  '';
  # Copies an AAB without the signature it has. The build signs every bundle (with a throwaway key
  # when it has no other), and jarsigner only adds a signature: under another alias the bundle
  # would end up with two signers.
  dropSignatures = builtins.toFile "drop-jar-signatures.py" ''
    import shutil, sys, zipfile

    def is_signature(name):
        folder, _, base = name.upper().rpartition("/")
        return folder == "META-INF" and (
            base.endswith((".SF", ".RSA", ".DSA", ".EC")) or base.startswith("SIG-")
        )

    source, target = sys.argv[1:3]
    with zipfile.ZipFile(source) as old:
        signatures = [info.filename for info in old.infolist() if is_signature(info.filename)]
        if not signatures:
            shutil.copyfile(source, target)
            sys.exit(0)
        with zipfile.ZipFile(target, "w") as new:
            for info in old.infolist():
                if info.filename in signatures:
                    continue
                copy = zipfile.ZipInfo(info.filename, info.date_time)
                copy.compress_type = info.compress_type
                copy.external_attr = info.external_attr
                new.writestr(copy, old.read(info))
    print("replacing the signature the bundle has: " + ", ".join(signatures), file=sys.stderr)
  '';
in
writeShellApplication {
  name = "brulion-android-sign";
  runtimeInputs = [
    apksigner
    jdk21_headless
    python3
    coreutils
    findutils # xargs, which apksigner's start script needs
    gnugrep
    gnused
  ];
  text = ''
    usage() {
      cat <<'EOF'
    Usage: brulion-android-sign INPUT.apk|INPUT.aab [options]

    Signs an Android package of Brulion with the release key (with --play: Google Play's upload
    key) and writes the signed copy to the current directory. The input is a package
    scripts/tauri-android-build.sh made on a machine without the key, which it signs with a
    throwaway key (dist-android-tauri/brulion-<version>-<abi>.apk, brulion-<version>-tauri.apk,
    brulion-<version>-tauri.aab), or an unsigned one of its Gradle project
    (src-tauri/gen/android/app/build/outputs/apk/*/release/app-*-release-unsigned.apk,
    .../outputs/bundle/*/app-*.aab). A signature the input has is replaced. An APK is verified
    after signing (apksigner verify, zip alignment for 16 KB pages), an AAB with jarsigner -verify.

    Options (and the environment variables they default to):
      --keystore PATH       keystore ($BRULION_ANDROID_KEYSTORE; else the build's variables, below;
                            else ''${XDG_DATA_HOME:-~/.local/share}/brulion/brulion-release.jks,
                            with --play brulion-play-upload.jks: the keys of
                            scripts/android-new-keystore.sh)
      --password-file PATH  file holding the keystore password
                            ($BRULION_ANDROID_KEYSTORE_PASSWORD_FILE). Without one: the build's
                            password variable (below), else the keystore's path with .password
                            instead of .jks if that file exists, else apksigner (jarsigner for
                            an AAB) asks.
      --alias ALIAS         key alias ($BRULION_ANDROID_KEY_ALIAS; else the build's alias variable,
                            below; default: the keystore's only key)
      --play                sign for Google Play ($BRULION_ANDROID_PLAY=1): the upload key's
                            variables and default keystore come first
      --out PATH            the signed file (default: ./<input name without -unsigned>)
      -h, --help            this help

    The build's variables are the ones scripts/tauri-android-build.sh and
    .github/workflows/tauri-android.yml sign with, in the same order. The first group that names
    a keystore gives the keystore, the password and the alias, and no other group is read:
      1. only with --play:
         PLAY_UPLOAD_KEYSTORE_BASE64, else PLAY_UPLOAD_KEYSTORE_PATH, else PLAY_UPLOAD_KEYSTORE_FILE
         PLAY_UPLOAD_KEYSTORE_STORE_PASS  PLAY_UPLOAD_KEYSTORE_ALIAS  PLAY_UPLOAD_KEYSTORE_KEY_PASS
      2. the release key:
         ANDROID_KEYSTORE_BASE64, else ANDROID_KEYSTORE_FILE
         ANDROID_KEYSTORE_PASSWORD  ANDROID_KEY_ALIAS  ANDROID_KEY_PASSWORD
      3. the release key under its names from before Tauri:
         QT_ANDROID_KEYSTORE_BASE64, else QT_ANDROID_KEYSTORE_PATH, else QT_ANDROID_KEYSTORE_FILE
         QT_ANDROID_KEYSTORE_STORE_PASS  QT_ANDROID_KEYSTORE_ALIAS  QT_ANDROID_KEYSTORE_KEY_PASS
    With --keystore, $BRULION_ANDROID_KEYSTORE or a default keystore, the password is the first
    of these groups' passwords that is set, and the alias the first of their aliases.
    A key password (the last name of each group) is used together with its group's keystore
    password; without one the key password is the keystore password (PKCS12 keystores have only
    one). Passwords are never put on a command line.
    EOF
    }
    die() {
      printf 'brulion-android-sign: %s\n' "$*" >&2
      exit 1
    }

    input=
    keystore=''${BRULION_ANDROID_KEYSTORE:-}
    password_file=''${BRULION_ANDROID_KEYSTORE_PASSWORD_FILE:-}
    alias=''${BRULION_ANDROID_KEY_ALIAS:-}
    play=0
    [[ ''${BRULION_ANDROID_PLAY:-0} != 1 ]] || play=1
    out=
    while (($#)); do
      case $1 in
        -h | --help) usage; exit 0 ;;
        --keystore) keystore=''${2:?--keystore needs a path}; shift 2 ;;
        --password-file) password_file=''${2:?--password-file needs a path}; shift 2 ;;
        --alias) alias=''${2:?--alias needs a name}; shift 2 ;;
        --play) play=1; shift ;;
        --out) out=''${2:?--out needs a path}; shift 2 ;;
        -*) die "unknown option: $1 (see --help)" ;;
        *)
          [[ -z $input ]] || die "only one input file, got '$input' and '$1'"
          input=$1
          shift
          ;;
      esac
    done
    [[ -n $input ]] || { usage >&2; exit 1; }
    [[ -f $input ]] || die "no such file: $input"

    name=$(basename -- "$input")
    case $name in
      *.apk) kind=apk ;;
      *.aab) kind=aab ;;
      *) die "$input is neither an .apk nor an .aab" ;;
    esac
    out=''${out:-./''${name/-unsigned/}}
    [[ $(realpath -m -- "$out") != "$(realpath -- "$input")" ]] || die "--out must differ from the input"

    tmp=$(mktemp -d)
    trap 'rm -rf -- "$tmp"' EXIT

    # The signing variables of scripts/tauri-android-build.sh (configure_signing), a group a line
    # and in its order: the keystore as base64, its path (two names), the store password, the key
    # password, the alias. The upload key's group counts only for Google Play, as there.
    groups=()
    ((play == 0)) || groups+=(
      "PLAY_UPLOAD_KEYSTORE_BASE64 PLAY_UPLOAD_KEYSTORE_PATH PLAY_UPLOAD_KEYSTORE_FILE PLAY_UPLOAD_KEYSTORE_STORE_PASS PLAY_UPLOAD_KEYSTORE_KEY_PASS PLAY_UPLOAD_KEYSTORE_ALIAS"
    )
    groups+=(
      "ANDROID_KEYSTORE_BASE64 ANDROID_KEYSTORE_FILE ANDROID_KEYSTORE_FILE ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_PASSWORD ANDROID_KEY_ALIAS"
      "QT_ANDROID_KEYSTORE_BASE64 QT_ANDROID_KEYSTORE_PATH QT_ANDROID_KEYSTORE_FILE QT_ANDROID_KEYSTORE_STORE_PASS QT_ANDROID_KEYSTORE_KEY_PASS QT_ANDROID_KEYSTORE_ALIAS"
    )
    keystore_var=
    pass_var=
    key_pass_var=
    env_alias=
    if [[ -z $keystore ]]; then
      # The first group that names a keystore is taken whole, as the build takes it.
      for group in "''${groups[@]}"; do
        read -r v_base64 v_path v_file v_pass v_key_pass v_alias <<<"$group"
        if [[ -n ''${!v_base64:-} ]]; then
          keystore_var=$v_base64
          keystore=$tmp/keystore.jks
          (
            umask 077
            printf '%s' "''${!v_base64}" | tr -d ' \t\r\n' | base64 --decode >"$keystore" 2>/dev/null
          ) || die "\$$v_base64 is not valid base64"
          [[ -s $keystore ]] || die "\$$v_base64 holds no keystore"
        elif [[ -n ''${!v_path:-} ]]; then
          keystore_var=$v_path
          keystore=''${!v_path}
        elif [[ -n ''${!v_file:-} ]]; then
          keystore_var=$v_file
          keystore=''${!v_file}
        else
          continue
        fi
        [[ -z ''${!v_pass:-} ]] || pass_var=$v_pass
        [[ -z ''${!v_key_pass:-} ]] || key_pass_var=$v_key_pass
        env_alias=''${!v_alias:-}
        break
      done
    fi
    if [[ -z $keystore_var ]]; then
      # A keystore of this tool's own (--keystore, $BRULION_ANDROID_KEYSTORE, the default one):
      # the first password and the first alias the groups hold.
      for group in "''${groups[@]}"; do
        read -r _ _ _ v_pass v_key_pass v_alias <<<"$group"
        if [[ -z $pass_var && -n ''${!v_pass:-} ]]; then
          pass_var=$v_pass
          [[ -z ''${!v_key_pass:-} ]] || key_pass_var=$v_key_pass
        fi
        [[ -n $env_alias ]] || env_alias=''${!v_alias:-}
      done
    fi
    new_keystore=scripts/android-new-keystore.sh
    if [[ -z $keystore ]]; then
      keystore=''${XDG_DATA_HOME:-''${HOME:-}/.local/share}/brulion/brulion-release.jks
      if ((play)); then
        keystore=''${keystore%/*}/brulion-play-upload.jks
        new_keystore+=" --play"
      fi
    fi
    if [[ ! -f $keystore ]]; then
      [[ -z $keystore_var ]] || die "no keystore at $keystore (\$$keystore_var)"
      die "no keystore at $keystore (--keystore, or create one with $new_keystore)"
    fi
    # Which key signs, said before any password prompt: a variable of the build is named.
    if [[ $keystore == "$tmp"/* ]]; then
      echo "keystore: \$$keystore_var" >&2
    elif [[ -n $keystore_var ]]; then
      echo "keystore: $keystore (\$$keystore_var)" >&2
    else
      echo "keystore: $keystore" >&2
    fi
    alias=''${alias:-$env_alias}

    # The password, never on a command line: a given password file, else the build's variable,
    # else the file next to the keystore, else apksigner or jarsigner asks.
    if [[ -z $password_file && -z $pass_var && -f ''${keystore%.jks}.password ]]; then
      password_file=''${keystore%.jks}.password
    fi
    ks_pass=()
    jar_pass=()
    jar_key_pass=()
    if [[ -n $password_file ]]; then
      [[ -r $password_file ]] || die "cannot read the password file $password_file"
      ks_pass=(--ks-pass "file:$password_file")
      jar_pass=(-storepass:file "$password_file")
    elif [[ -n $pass_var ]]; then
      ks_pass=(--ks-pass "env:$pass_var")
      jar_pass=(-storepass:env "$pass_var")
      if [[ -n $key_pass_var ]]; then
        ks_pass+=(--key-pass "env:$key_pass_var")
        jar_key_pass=(-keypass:env "$key_pass_var")
      fi
    fi

    mkdir -p -- "$(dirname -- "$out")"

    if [[ $kind == apk ]]; then
      alias_args=()
      [[ -z $alias ]] || alias_args=(--ks-key-alias "$alias")
      # apksigner replaces a signature the APK has and aligns uncompressed entries itself (native
      # libraries to 16 KB pages).
      # Its Java stack trace on a wrong password is shortened (but a password prompt must show).
      log=/dev/stderr
      ((''${#ks_pass[@]} == 0)) || log=$tmp/apksigner.log
      if ! apksigner sign --ks "$keystore" "''${alias_args[@]}" "''${ks_pass[@]}" \
        --v4-signing-enabled false --out "$tmp/signed.apk" "$input" 2>"$log"; then
        [[ $log == /dev/stderr ]] || grep -v -E '^\s+(at |\.\.\. [0-9]+ more)' "$log" | head -n 3 >&2 || true
        die "apksigner could not sign $input (wrong password or alias?)"
      fi
      # The signer's lines are "Signer #1 certificate …" or, from an APK without the v1 scheme
      # (minSdkVersion 24 and later, as Brulion's), "V3.0 Signer: certificate …".
      apksigner verify --print-certs "$tmp/signed.apk" |
        grep -E '^(Signer #1|V[0-9.]+ Signer:) certificate (DN|SHA-256 digest):' ||
        die "apksigner cannot verify the signed APK"
      python3 ${checkAlignment} "$tmp/signed.apk" || die "the signed APK is not aligned for 16 KB pages"
    else
      if [[ -z $alias && ''${#jar_pass[@]} -gt 0 ]]; then
        alias=$(keytool -list -keystore "$keystore" "''${jar_pass[@]}" 2>/dev/null |
          sed -nE 's/^([^,]+), .*PrivateKeyEntry.*/\1/p' | head -n 1)
      fi
      [[ -n $alias ]] || die "jarsigner needs the key alias: pass --alias"
      python3 ${dropSignatures} "$input" "$tmp/signed.aab" || die "cannot read $input (not an AAB?)"
      chmod u+w -- "$tmp/signed.aab"
      # jarsigner prints its errors ("jarsigner error: …") on stdout: show only those (not the
      # "jar signed." chatter); its password prompt goes to stderr and stays visible.
      if ! jarsigner -keystore "$keystore" "''${jar_pass[@]}" "''${jar_key_pass[@]}" "$tmp/signed.aab" "$alias" |
        { grep -E '^jarsigner' >&2 || true; }; then
        die "jarsigner could not sign $input (wrong password or alias?)"
      fi
      jarsigner -verify "$tmp/signed.aab" >/dev/null || die "jarsigner cannot verify the signed AAB"
    fi
    mv -f -- "$tmp/signed.$kind" "$out"
    echo "signed: $out ($(du -h -- "$out" | cut -f1))"
  '';

  meta = {
    description = "Signs Brulion's Android APK/AAB with the release key (at run time)";
    license = lib.licenses.agpl3Plus;
    mainProgram = "brulion-android-sign";
  };
}
