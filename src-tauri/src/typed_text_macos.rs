//! What is typed stays as it was typed on macOS.
//!
//! WKWebView hands typed text to the system's text checker, which by the user's keyboard settings
//! — on in a new account — makes a long dash of `--` and curly quotes of straight ones, in every
//! field that does not turn spell checking off. In Brulion they are syntax: a CSS snippet's
//! `--brulion-font-scale`, an agent's command line, `"termin oddania"::` in a query, a path.
//! WebKitGTK, WebView2 and Android's WebView have no such thing. In a note's blocks Brulion makes
//! its own `—` and `…` where they belong (not in code) and the user can turn that off.
//!
//! WebKit asks the app's user defaults before the system's setting, once, when the first page
//! comes to a text field. The words the user has the system replace are left to it.

use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSUserDefaults};

/// WebKit's names of the two (`Source/WebKit/UIProcess/mac/TextCheckerMac.mm`).
const SUBSTITUTIONS: [&str; 2] = [
    "WebAutomaticDashSubstitutionEnabled",
    "WebAutomaticQuoteSubstitutionEnabled",
];

/// Turns the two off for Brulion's windows; call it before the first of them is made. They are the
/// app's defaults only: nothing is stored, and `defaults write` still has the last word.
#[allow(unsafe_code)]
pub fn keep_dashes_and_quotes() {
    let names = SUBSTITUTIONS.map(NSString::from_str);
    let off = NSNumber::new_bool(false);
    let off: &AnyObject = &off;
    let defaults = NSDictionary::from_slices(&[&*names[0], &*names[1]], &[off, off]);
    // SAFETY: the dictionary has strings as keys and property-list values, as it has to.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}
