# Writes OUT, a C++ file defining brulion::atrament::<NAME> (default kAtramentWgsl) as the text of
# IN: a GPU renderer's shaders compiled in (atrament.wgsl for WebGPU, atrament.glsl for WebGL2), no
# file to find at run time.
if(NOT NAME)
    set(NAME kAtramentWgsl)
endif()
file(READ "${IN}" _text)
file(WRITE "${OUT}" "// Generated from ${IN} (src/atrament/gpu/embedwgsl.cmake).\nnamespace brulion::atrament {\nextern const char *const ${NAME};\nconst char *const ${NAME} = R\"wgsl(${_text})wgsl\";\n}\n")
