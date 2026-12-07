//! Password-protected sites (docs/UI.md "Publishing" → "Password-protected pages"): a built site
//! ([`crate::site`]) turned into one that holds only ciphertext, opened with the password in the
//! browser through WebCrypto (`protect.h`, `protect.cpp`).
//!
//! The scheme (version 1):
//!
//! * `K` = PBKDF2-HMAC-SHA256(password as UTF-8, the site's salt, iterations, 32 bytes) — once a
//!   session in the browser (remembered in sessionStorage as K, never the password)
//! * a page: `index.html` stays `index.html`, every other page goes to `p/<name>.html`, every
//!   other file (pictures, attachments) to `f/<name>`, with `<name>` = the first 10 bytes of
//!   HMAC-SHA256(K, "name" 0x00 old path) in hex — the names tell nothing without the password;
//!   `style.css` and `.nojekyll` stay as they are (the site's own, no note content)
//! * sealing: salt = HMAC-SHA256(K, "salt" 0x00 new path)[0..16), key = HMAC-SHA256(K, salt),
//!   iv = HMAC-SHA256(key, plaintext)[0..12) (deterministic: an unchanged page is the same bytes,
//!   so the incremental publish sends it once), AES-256-GCM, no AAD, 16-byte tag
//! * a page: the lock page: a generic title, the password form and an inline script (no external
//!   resources, no eval, no inline handlers), the sealed page in
//!   `<script type="application/json" id="brulion-sealed">{"v":1,"kdf":"PBKDF2","hash":
//!   "SHA-256","iterations":N,"salt":B64,"page":B64 (sealing salt),"iv":B64,"data":B64
//!   (ciphertext + tag)}</script>`; the plaintext is the page's HTML with its links rewritten to
//!   the new names (a picture's src / a file's href as `data-sealed-src` / `data-sealed-href`,
//!   which the script fills with the decrypted file's blob: URL)
//! * a file: "BRL1", sealing salt (16), iv (12), ciphertext + tag of: `{"name":…,"type":…}` (JSON,
//!   one line), "\n", the file's bytes
//!
//! Differences from the C++: the MIME type of a file is `brulion_io`'s table (`mime_for_path`), not
//! the system's database (`QMimeDatabase`): a few types differ (`.ico`: image/x-icon) and the rare
//! file types the table does not know are "application/octet-stream".

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, LazyLock, Mutex};

use brulion_crypto::{Hash, SecureBytes, aesgcm, encode_base64, hmac, pbkdf2, random_bytes, wipe};
use brulion_io::FileEntry;
use brulion_io::exportutil::mime_for_path;
use brulion_qt::percent_decoded;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_tr::tr;
use brulion_util::paths;
use regex::Regex;

/// PBKDF2-HMAC-SHA256 rounds of a protected site: OWASP's figure for SHA-256, the strength of the
/// 220 000 SHA-512 rounds of the encrypted notes.
pub const PROTECT_ITERATIONS: u32 = 600_000;
/// Bytes of a site's salt.
pub const PROTECT_SALT_SIZE: usize = 16;
/// What a sealed file starts with.
pub const PROTECT_FILE_MAGIC: &[u8; 4] = b"BRL1";

const NAME_BYTES: usize = 10;
const SEAL_SALT_SIZE: usize = 16;
const IV_SIZE: usize = aesgcm::STANDARD_IV_SIZE;

/// A source of random bytes the tests fix (`crypto::RandomSource`): `None` is the system's.
pub type RandomFn = Arc<Mutex<dyn FnMut(&mut [u8]) + Send>>;

#[derive(Clone)]
pub struct SiteProtection {
    /// "" — no password: [`protect_site`] refuses ("no-page-password").
    pub password: String,
    /// The site's salt (`PublishTarget::protect_salt` decoded); shorter than
    /// [`PROTECT_SALT_SIZE`]: a random one from `random` (the pages then change with every
    /// build).
    pub salt: Vec<u8>,
    pub iterations: u32,
    pub random: Option<RandomFn>,
}

impl Default for SiteProtection {
    fn default() -> Self {
        SiteProtection {
            password: String::new(),
            salt: Vec::new(),
            iterations: PROTECT_ITERATIONS,
            random: None,
        }
    }
}

// (The password is never printed.)
impl fmt::Debug for SiteProtection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SiteProtection")
            .field("password", &"…")
            .field("salt", &self.salt.len())
            .field("iterations", &self.iterations)
            .finish_non_exhaustive()
    }
}

/// The lock page's words (translated: [`lock_texts`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LockTexts {
    /// "Protected page" — the page's `<title>` and heading.
    pub title: String,
    /// "Type the password to read this page."
    pub prompt: String,
    /// The field's label.
    pub password: String,
    /// "Remember it until the browser is closed".
    pub remember: String,
    /// The button.
    pub open: String,
    /// "Opening…".
    pub opening: String,
    /// "Wrong password."
    pub wrong: String,
    /// No WebCrypto (plain http).
    pub insecure: String,
    /// JavaScript off.
    pub no_script: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProtectedSite {
    /// The site's new files (paths as above).
    pub files: Vec<FileEntry>,
    /// "" | "no-page-password".
    pub error_code: String,
}

/// The lock page's script: reads the sealed page, derives K from the password (or takes it from
/// sessionStorage), opens the page and puts it in place of the lock page (DOMParser: nothing of it
/// runs), then fetches and opens the files its pictures and links name. Only DOM and WebCrypto: no
/// eval, no inline handlers, no external resource.
const LOCK_SCRIPT: &str = r##"(function(){
"use strict";
var d=document,sealed=JSON.parse(d.getElementById("brulion-sealed").textContent);
var form=d.getElementById("brulion-unlock"),input=d.getElementById("brulion-password");
var remember=d.getElementById("brulion-remember"),note=d.getElementById("brulion-note");
var button=form.querySelector("button"),subtle=window.crypto&&window.crypto.subtle;
var slot="brulion-key:"+sealed.salt;
function bytes(t){var s=atob(t),o=new Uint8Array(s.length);for(var i=0;i<s.length;i++)o[i]=s.charCodeAt(i);return o;}
function base64(b){var a=new Uint8Array(b),s="";for(var i=0;i<a.length;i++)s+=String.fromCharCode(a[i]);return btoa(s);}
function say(what){note.textContent=form.getAttribute("data-"+what);note.hidden=false;}
function stored(){try{return sessionStorage.getItem(slot);}catch(e){return null;}}
function keep(k){try{sessionStorage.setItem(slot,base64(k));}catch(e){}}
function forget(){try{sessionStorage.removeItem(slot);}catch(e){}}
async function open(k,salt,iv,data){
var mac=await subtle.importKey("raw",k,{name:"HMAC",hash:"SHA-256"},false,["sign"]);
var key=await subtle.importKey("raw",await subtle.sign("HMAC",mac,salt),"AES-GCM",false,["decrypt"]);
return new Uint8Array(await subtle.decrypt({name:"AES-GCM",iv:iv},key,data));}
async function derive(password){
var base=await subtle.importKey("raw",new TextEncoder().encode(password),"PBKDF2",false,["deriveBits"]);
return new Uint8Array(await subtle.deriveBits({name:"PBKDF2",hash:"SHA-256",salt:bytes(sealed.salt),iterations:sealed.iterations},base,256));}
async function fill(el,attr,k){
try{var r=await fetch(el.getAttribute("data-sealed-"+attr));if(!r.ok)return;
var all=new Uint8Array(await r.arrayBuffer());
var p=await open(k,all.subarray(4,20),all.subarray(20,32),all.subarray(32)),n=p.indexOf(10);
var head=JSON.parse(new TextDecoder().decode(p.subarray(0,n)));
el.setAttribute(attr,URL.createObjectURL(new Blob([p.subarray(n+1)],{type:head.type})));
if(attr==="href"&&!el.hasAttribute("download"))el.setAttribute("download",head.name);
}catch(e){}}
async function unlock(k){
var html=new TextDecoder().decode(await open(k,bytes(sealed.page),bytes(sealed.iv),bytes(sealed.data)));
var page=new DOMParser().parseFromString(html,"text/html");
d.replaceChild(d.adoptNode(page.documentElement),d.documentElement);
var t=location.hash&&d.getElementById(decodeURIComponent(location.hash.slice(1)));
if(t)t.scrollIntoView();
var els=d.querySelectorAll("[data-sealed-src],[data-sealed-href]");
for(var i=0;i<els.length;i++)fill(els[i],els[i].hasAttribute("data-sealed-src")?"src":"href",k);}
if(!subtle){say("insecure");input.disabled=true;button.disabled=true;return;}
form.addEventListener("submit",async function(ev){
ev.preventDefault();if(!input.value)return;
button.disabled=true;note.hidden=true;say("opening");
try{var k=await derive(input.value);}catch(e){say("insecure");button.disabled=false;return;}
try{await unlock(k);}catch(e){say("wrong");button.disabled=false;input.select();return;}
if(remember.checked)keep(k);});
var saved=stored();
if(saved){form.hidden=true;unlock(bytes(saved)).catch(function(){forget();form.hidden=false;input.focus();});}
})();
"##;

const LOCK_STYLE: &str = r##":root{color-scheme:light dark;--bg:#fbfaf7;--fg:#1f1d1a;--muted:#6b665e;--line:#d9d4ca;--accent:#3a6ea5}
@media (prefers-color-scheme:dark){:root{--bg:#1b1a18;--fg:#ece8e1;--muted:#a39d93;--line:#3b3833;--accent:#8db4e2}}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:var(--bg);color:var(--fg);
font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
form{width:min(22rem,calc(100vw - 2rem));display:flex;flex-direction:column;gap:.75rem}
h1{font-size:1.4rem;margin:0}p{margin:0;color:var(--muted)}
input[type=password]{font:inherit;padding:.5rem .7rem;border:1px solid var(--line);border-radius:6px;background:transparent;color:inherit}
label.remember{display:flex;gap:.5rem;align-items:center;color:var(--muted);font-size:.9rem}
button{font:inherit;padding:.5rem;border:0;border-radius:6px;background:var(--accent);color:#fff;cursor:pointer}
button:disabled{opacity:.6}#brulion-note{color:var(--fg)}
"##;

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// An attribute value as the exporter escaped it, read back.
fn unescape_html(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(b & 15), 16).unwrap_or('0'));
    }
    out
}

fn hmac_of(key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac(Hash::Sha256, key, data)
}

fn labelled(label: &str, path: &str) -> Vec<u8> {
    let mut out = label.as_bytes().to_vec();
    out.push(0);
    out.extend_from_slice(path.as_bytes());
    out
}

/// The relative URL from folder `from_dir` to site path `to` (both of the protected site's paths:
/// plain ASCII, no encoding needed).
fn relative_url(from_dir: &str, to: &str) -> String {
    if from_dir.is_empty() {
        return to.to_owned();
    }
    let from: Vec<&str> = from_dir.split('/').collect();
    let target: Vec<&str> = to.split('/').collect();
    let mut common = 0;
    while common < from.len() && common + 1 < target.len() && from[common] == target[common] {
        common += 1;
    }
    let mut out = "../".repeat(from.len() - common);
    out.push_str(&target[common..].join("/"));
    out
}

/// Does `url` name a place of its own (a scheme, an absolute path, only a fragment or a query)?
fn is_own_place(url: &str) -> bool {
    if url.is_empty() || url.starts_with(['#', '/', '?']) {
        return true;
    }
    let Some(colon) = url.find(':') else {
        return false;
    };
    let before = |at: Option<usize>| at.is_none_or(|at| colon < at);
    before(url.find('/')) && before(url.find('?')) && before(url.find('#'))
}

struct Sealed {
    salt: Vec<u8>,
    iv: Vec<u8>,
    /// Ciphertext + tag.
    data: Vec<u8>,
}

fn seal(k: &SecureBytes, new_path: &str, plaintext: &[u8]) -> Sealed {
    let mut salt = hmac_of(k.as_slice(), &labelled("salt", new_path));
    salt.truncate(SEAL_SALT_SIZE);
    let mut key = hmac_of(k.as_slice(), &salt);
    let mut iv = hmac_of(&key, plaintext);
    iv.truncate(IV_SIZE);
    let data = aesgcm::seal(&key, &iv, &[], plaintext);
    wipe(&mut key);
    Sealed { salt, iv, data }
}

/// One HTML file's links rewritten to the protected site's names.
fn rewrite_links(
    html: &str,
    old_path: &str,
    new_path: &str,
    moved: &HashMap<String, String>,
    sealed_files: &HashMap<String, String>,
) -> String {
    static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"([ \t\n\x0B\x0C\r])(href|src)="([^"]*)""#).expect("a valid pattern")
    });
    let old_dir = paths::dirname(old_path);
    let new_dir = paths::dirname(new_path);
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    for m in ATTRIBUTE.captures_iter(html) {
        let whole = m.get(0).expect("the whole match");
        let space = m.get(1).map_or("", |g| g.as_str());
        let attribute = m.get(2).map_or("", |g| g.as_str());
        let value = unescape_html(m.get(3).map_or("", |g| g.as_str()));
        if is_own_place(&value) {
            continue;
        }
        let cut = value.find(['#', '?']).unwrap_or(value.len());
        let rest = &value[cut..];
        let decoded = percent_decoded(&value[..cut]);
        let path = paths::normalize(&if old_dir.is_empty() {
            decoded
        } else {
            format!("{old_dir}/{decoded}")
        });
        let replacement = if let Some(file) = sealed_files.get(&path) {
            format!(
                "{space}data-sealed-{attribute}=\"{}\"",
                relative_url(new_dir, file)
            )
        } else if let Some(page) = moved.get(&path) {
            let fragment = if rest.starts_with('#') { rest } else { "" };
            format!(
                "{space}{attribute}=\"{}{}\"",
                relative_url(new_dir, page),
                escape_html(fragment)
            )
        } else {
            continue;
        };
        out.push_str(&html[last..whole.start()]);
        out.push_str(&replacement);
        last = whole.end();
    }
    out.push_str(&html[last..]);
    out
}

fn lock_page(sealed: &Sealed, site_salt: &[u8], iterations: u32, t: &LockTexts) -> String {
    let json = format!(
        r#"{{"v":1,"kdf":"PBKDF2","hash":"SHA-256","iterations":{iterations},"salt":"{}","page":"{}","iv":"{}","data":"{}"}}"#,
        encode_base64(site_salt),
        encode_base64(&sealed.salt),
        encode_base64(&sealed.iv),
        encode_base64(&sealed.data),
    );
    let attr = |name: &str, value: &str| format!(" {name}=\"{}\"", escape_html(value));
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta name=\"robots\" content=\"noindex, nofollow, noarchive\">\n");
    out.push_str("<meta name=\"referrer\" content=\"no-referrer\">\n");
    out.push_str("<meta name=\"generator\" content=\"Brulion\">\n<title>");
    out.push_str(&escape_html(&t.title));
    out.push_str("</title>\n<style>\n");
    out.push_str(LOCK_STYLE);
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str("<form id=\"brulion-unlock\"");
    out.push_str(&attr("data-wrong", &t.wrong));
    out.push_str(&attr("data-insecure", &t.insecure));
    out.push_str(&attr("data-opening", &t.opening));
    out.push_str(">\n<h1>");
    out.push_str(&escape_html(&t.title));
    out.push_str("</h1>\n<p>");
    out.push_str(&escape_html(&t.prompt));
    out.push_str("</p>\n<input type=\"password\" id=\"brulion-password\" autocomplete=\"current-password\"");
    out.push_str(&attr("aria-label", &t.password));
    out.push_str(&attr("placeholder", &t.password));
    out.push_str(" autofocus required>\n<label class=\"remember\"><input type=\"checkbox\" id=\"brulion-remember\" checked> ");
    out.push_str(&escape_html(&t.remember));
    out.push_str("</label>\n<button type=\"submit\">");
    out.push_str(&escape_html(&t.open));
    out.push_str("</button>\n<p id=\"brulion-note\" role=\"status\" aria-live=\"polite\" hidden></p>\n<noscript><p>");
    out.push_str(&escape_html(&t.no_script));
    out.push_str("</p></noscript>\n</form>\n<script type=\"application/json\" id=\"brulion-sealed\">");
    out.push_str(&json);
    out.push_str("</script>\n<script>\n");
    out.push_str(LOCK_SCRIPT);
    out.push_str("</script>\n</body>\n</html>\n");
    out
}

fn is_html(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// The site's own files that hold no note content: kept as they are.
fn is_plain_site_file(path: &str) -> bool {
    path == "style.css" || path == ".nojekyll"
}

/// The lock page's words, translated.
pub fn lock_texts() -> LockTexts {
    LockTexts {
        title: tr!("PublishMessages", "Protected page"),
        prompt: tr!("PublishMessages", "Type the password to read this page."),
        password: tr!("PublishMessages", "Password"),
        remember: tr!("PublishMessages", "Remember it until the browser is closed"),
        open: tr!("PublishMessages", "Open"),
        opening: tr!("PublishMessages", "Opening…"),
        wrong: tr!("PublishMessages", "Wrong password."),
        insecure: tr!(
            "PublishMessages",
            "This browser cannot open the page here: it needs a secure (https) address and a current browser."
        ),
        no_script: tr!(
            "PublishMessages",
            "The page opens with JavaScript: turn it on to type the password."
        ),
    }
}

/// Protect the built site `files` (site-relative paths, as `html_site_files` or the one-document
/// export make them, without the search's files): pure, any thread (one PBKDF2: a fraction of a
/// second).
pub fn protect_site(
    files: &[FileEntry],
    protection: &SiteProtection,
    texts: &LockTexts,
) -> ProtectedSite {
    let mut out = ProtectedSite::default();
    if protection.password.is_empty() {
        out.error_code = "no-page-password".to_owned();
        return out;
    }
    let salt = if protection.salt.len() >= PROTECT_SALT_SIZE {
        protection.salt.clone()
    } else {
        match &protection.random {
            Some(random) => {
                let mut guard = random.lock().unwrap_or_else(|e| e.into_inner());
                let source: &mut dyn FnMut(&mut [u8]) = &mut *guard;
                random_bytes(PROTECT_SALT_SIZE, Some(source))
            }
            None => random_bytes(PROTECT_SALT_SIZE, None),
        }
    };
    let iterations = protection.iterations.max(1);
    let password = SecureBytes::from_utf8(&protection.password);
    let k = pbkdf2(Hash::Sha256, password.as_slice(), &salt, iterations, 32);

    // The new names.
    let mut moved: HashMap<String, String> = HashMap::new(); // old path -> new path (pages and the site's own files)
    let mut sealed_files: HashMap<String, String> = HashMap::new(); // old path -> new path (files)
    let mut taken: HashMap<String, String> = HashMap::new();
    let name = |path: &str| {
        let mac = hmac_of(k.as_slice(), &labelled("name", path));
        hex(&mac[..NAME_BYTES])
    };
    for f in files {
        let mut to = if is_plain_site_file(&f.path) || f.path == "index.html" {
            f.path.clone()
        } else if is_html(&f.path) {
            format!("p/{}.html", name(&f.path))
        } else {
            format!("f/{}", name(&f.path))
        };
        if taken.contains_key(&to) {
            // Never with 80 bits of HMAC; a clash keeps the files apart anyway.
            to = format!("{to}-{}", taken.len());
        }
        taken.insert(to.clone(), f.path.clone());
        if is_html(&f.path) || is_plain_site_file(&f.path) {
            moved.insert(f.path.clone(), to);
        } else {
            sealed_files.insert(f.path.clone(), to);
        }
    }

    for f in files {
        if is_plain_site_file(&f.path) {
            out.files.push(f.clone());
            continue;
        }
        if is_html(&f.path) {
            let to = moved.get(&f.path).cloned().unwrap_or_default();
            let text = brulion_qt::from_utf8(&f.data);
            let html = rewrite_links(&text, &f.path, &to, &moved, &sealed_files).into_bytes();
            let page = lock_page(&seal(&k, &to, &html), &salt, iterations, texts);
            out.files.push(FileEntry::new(to, page.into_bytes()));
            continue;
        }
        let to = sealed_files.get(&f.path).cloned().unwrap_or_default();
        let mut head = Object::new();
        head.insert("name", paths::basename(&f.path));
        head.insert("type", mime_for_path(&f.path));
        let mut plain = to_json(&Value::Object(head), JsonFormat::Compact).into_bytes();
        plain.push(b'\n');
        plain.extend_from_slice(&f.data);
        let sealed = seal(&k, &to, &plain);
        wipe(&mut plain);
        let mut data = PROTECT_FILE_MAGIC.to_vec();
        data.extend_from_slice(&sealed.salt);
        data.extend_from_slice(&sealed.iv);
        data.extend_from_slice(&sealed.data);
        out.files.push(FileEntry::new(to, data));
    }
    out
}
