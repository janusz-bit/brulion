// SPDX-License-Identifier: MIT
// fnv1a32 / mulberry32 / fnv1aMulberry32Rng copied verbatim from ts-fsrs 6.0.1
// (dist/middlewares-*.cjs, MIT, open-spaced-repetition/ts-fsrs).
function fnv1a32(str) {
	let hash = 2166136261;
	for (let index = 0; index < str.length; index += 1) {
		hash ^= str.charCodeAt(index);
		hash = Math.imul(hash, 16777619);
	}
	return hash >>> 0;
}
function mulberry32(seed) {
	let a = seed >>> 0;
	return () => {
		let t = a += 1831565813;
		t = Math.imul(t ^ t >>> 15, t | 1);
		t ^= t + Math.imul(t ^ t >>> 7, t | 61);
		return ((t ^ t >>> 14) >>> 0) / 4294967296;
	};
}
const fnv1aMulberry32Rng = (seed) => mulberry32(fnv1a32(seed));
module.exports={fnv1a32,mulberry32,fnv1aMulberry32Rng};
