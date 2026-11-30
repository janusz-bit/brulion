# Writes OUT, a C++ file defining brulion::atrament::kAtramentWgsl as the text of IN (the WGSL
# shaders of the WebGPU renderer, compiled in: no file to find at run time).
file(READ "${IN}" _text)
file(WRITE "${OUT}" "// Generated from ${IN} (src/atrament/gpu/embedwgsl.cmake).\nnamespace brulion::atrament {\nextern const char *const kAtramentWgsl;\nconst char *const kAtramentWgsl = R\"wgsl(${_text})wgsl\";\n}\n")
