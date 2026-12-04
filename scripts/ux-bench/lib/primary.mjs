// primary.mjs — the variant each app is judged and counted in (docs/UX-BENCHMARK.md "Variants"): the
// desktop at night (every app's dark look; Brulion's new look, "Nocny 2"), the phone scenario on
// the phone. The other variants (light, Brulion's old look) are shot for comparison.
export const PRIMARY_VARIANTS = {
  desktop: { brulion: 'desktop-dark-new', obsidian: 'desktop-dark', t3code: 'desktop-dark' },
  phone: { brulion: 'phone-dark-new', obsidian: 'phone-dark', t3code: 'phone-dark' },
};
