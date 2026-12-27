project(
  'brulion-gtk4',
  'c',
  version: '0.55.0',
  default_options: [
    'c_std=c11',
    'warning_level=3',
    'werror=true',
  ],
)

cc = meson.get_compiler('c')

brulion_blood_lib_dir = get_option('brulion_blood_libdir')
if brulion_blood_lib_dir != ''
  brulion_blood_dep = cc.find_library('brulion_blood', dirs: [brulion_blood_lib_dir], required: true)
else
  brulion_blood_dep = cc.find_library('brulion_blood', required: true)
endif

controller_lib = static_library(
  'brulion_gtk_controller',
  sources: ['src/brulion_gtk_controller.c'],
  include_directories: include_directories('src'),
  dependencies: [brulion_blood_dep],
)

# Headless C11 controller test binary (runs without GTK4/display against libbrulion_blood.so)
controller_test_exe = executable(
  'test_gtk_controller',
  sources: ['tests/test_gtk_controller.c'],
  include_directories: include_directories('src'),
  link_with: [controller_lib],
  dependencies: [brulion_blood_dep],
)
test('gtk_controller_live_cabi', controller_test_exe)

# Full GTK4 + Libadwaita desktop GUI shell
gtk4_dep = dependency('gtk4', version: '>= 4.12', required: get_option('build_gui'))
adw_dep = dependency('libadwaita-1', version: '>= 1.4', required: get_option('build_gui'))

if gtk4_dep.found() and adw_dep.found()
  executable(
    'brulion-gtk4',
    sources: ['src/main.c'],
    include_directories: include_directories('src'),
    link_with: [controller_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep],
    install: true,
  )
  install_data('src/nocny2.css', install_dir: get_option('datadir') / 'brulion-gtk4')
endif
