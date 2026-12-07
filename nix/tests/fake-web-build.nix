# Stand-in for the Rust+WASM + Vite browser build (`scripts/wasm-web-pack.sh`) in the module tests:
# the same layout (`index.html`, `assets/*`, `wasm/brulion_wasm.js`, `wasm/brulion_wasm_bg.wasm`),
# with `wasm/brulion_wasm_bg.wasm` = about 1 MiB of compressible bytes starting with the
# WebAssembly magic.
{ runCommand }:

runCommand "brulion-web-fake" { } ''
  mkdir -p $out/assets $out/wasm $out/icons
  cat > $out/index.html <<'HTML'
  <!doctype html><html lang="pl"><head><meta charset="utf-8"><title>Brulion</title><link rel="stylesheet" href="./assets/index-abc123.css"></head>
  <body><div id="root"></div><script type="module" src="./assets/index-abc123.js"></script></body></html>
  HTML
  cp $out/index.html $out/404.html
  for f in assets/index-abc123.js wasm/brulion_wasm.js; do
    {
      echo "// zażółć gęślą jaźń"
      for i in $(seq 2000); do echo "export function f$i() { return $i; } // $f"; done
    } > $out/$f
  done
  echo "body { background: #000; color: #ededf0; } /* zażółć gęślą jaźń */" \
    > $out/assets/index-abc123.css
  { printf '\0asm\1\0\0\0'; for i in $(seq 61680); do printf 'brulion-%08d\n' $i; done; } \
    > $out/wasm/brulion_wasm_bg.wasm
  cp ${../../assets/logo.svg} $out/icons/logo.svg
  touch $out/.nojekyll
''
