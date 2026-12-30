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
math_dep = cc.find_library('m', required: false)
dl_dep = cc.find_library('dl', required: false)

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
  dependencies: [brulion_blood_dep, dl_dep],
)

# Headless C11 controller test binary (runs without GTK4/display against libbrulion_blood.so)
controller_test_exe = executable(
  'test_gtk_controller',
  sources: ['tests/test_gtk_controller.c'],
  include_directories: include_directories('src'),
  link_with: [controller_lib],
  dependencies: [brulion_blood_dep, dl_dep],
)
test('gtk_controller_live_cabi', controller_test_exe)

# Full GTK4 + Libadwaita desktop GUI shell
gtk4_dep = dependency('gtk4', version: '>= 4.12', required: get_option('build_gui'))
adw_dep = dependency('libadwaita-1', version: '>= 1.4', required: get_option('build_gui'))

if gtk4_dep.found() and adw_dep.found()
  gnome = import('gnome')
  icon_resources = gnome.compile_resources(
    'brulion-icons-resources',
    'resources/brulion-icons.gresource.xml',
    source_dir: ['resources/icons'],
    c_name: 'brulion_icons',
    extra_args: ['--manual-register'],
  )

  outliner_lib = static_library(
    'brulion_block_outliner',
    sources: ['src/views/brulion_block_outliner.c'],
    include_directories: include_directories('src/views'),
  )

  shell_sources = [
    'src/brulion_gtk_shell.c',
    'src/views/brulion_wave3_models.c',
    'src/views/views_notes.c',
    'src/views/views_knowledge.c',
    'src/views/views_code_ext.c',
    'src/views/views_settings.c',
    'src/views/views_aux.c',
    icon_resources,
  ]

  shell_lib = static_library(
    'brulion_gtk_shell',
    sources: shell_sources,
    include_directories: include_directories('src', 'src/views'),
    link_with: [controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  executable(
    'brulion-gtk4',
    sources: ['src/main.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
    install: true,
    install_rpath: '$ORIGIN/../lib',
  )

  install_data(
    ['src/nocny2.css', 'src/papier2.css'],
    install_dir: get_option('datadir') / 'brulion-gtk4',
  )

  gui_e2e_exe = executable(
    'test_gtk4_gui_e2e',
    sources: ['tests/test_gtk4_gui_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_gui_e2e_live',
    gui_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    # Full 21-destination / 20-Settings GTK4 GUI suite (~45s normal under software Mesa;
    # 60s timed out under 6-way parallel CI load in blood.yml).
    timeout: 180,
  )

  parity_e2e_exe = executable(
    'test_gtk4_desktop_parity_e2e',
    sources: ['tests/test_gtk4_desktop_parity_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_desktop_parity_e2e',
    parity_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    timeout: 90,
  )

  ime_atspi_e2e_exe = executable(
    'test_gtk4_ime_atspi_e2e',
    sources: ['tests/test_gtk4_ime_atspi_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_ime_atspi_e2e',
    ime_atspi_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    timeout: 90,
  )

  wave1_e2e_exe = executable(
    'test_gtk4_wave1_e2e',
    sources: ['tests/test_gtk4_wave1_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_wave1_e2e',
    wave1_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    timeout: 90,
  )

  wave2_e2e_exe = executable(
    'test_gtk4_wave2_outliner_e2e',
    sources: ['tests/test_gtk4_wave2_outliner_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_wave2_outliner_e2e',
    wave2_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    timeout: 90,
  )

  wave3_e2e_exe = executable(
    'test_gtk4_wave3_e2e',
    sources: ['tests/test_gtk4_wave3_e2e.c'],
    include_directories: include_directories('src', 'src/views'),
    link_with: [shell_lib, controller_lib, outliner_lib],
    dependencies: [gtk4_dep, adw_dep, brulion_blood_dep, math_dep, dl_dep],
    override_options: ['warning_level=2'],
  )

  test(
    'gtk4_wave3_e2e',
    wave3_e2e_exe,
    env: {
      'G_DEBUG': 'fatal-criticals',
      'GTK_A11Y': 'test',
      'BRULION_GTK4_CSS_DIR': meson.current_source_dir() / 'src',
    },
    timeout: 90,
  )
endif
