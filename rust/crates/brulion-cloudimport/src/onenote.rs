//! Microsoft Graph's OneNote API (`OneNoteDownload`): `GET /me/onenote/notebooks`; per chosen
//! notebook its sections and section groups (recursively), each section's pages (pagelevel=true:
//! level and order, @odata paging), each page's content (HTML) and the resources it shows
//! (pictures in full resolution, attached files). The files: `OneNote/onenote.json` (the io
//! module's "onenote" manifest), `OneNote/pages/<n>.html`, `OneNote/resources/<n>.<ext>`.
//!
//! The access token is the one of the mstodo module's device-code sign-in with the scope
//! Notes.Read. Only graph.microsoft.com is asked, always with the token; a picture on another site
//! stays its address in the page.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::Url;
use brulion_tr::tr;
use regex::Regex;

use crate::apiclient::{ApiRequest, CloudHost, is_https_host};
use crate::download::{
    Core, Download, attribute_value, decode_entities, extension_for, object_of, segment, strict_url,
};

const GRAPH_HOST: &str = "graph.microsoft.com";
const MAX_GROUP_DEPTH: usize = 8;
const MAX_PAGES: usize = 20000;

/// A notebook of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneNoteNotebook {
    pub id: String,
    pub name: String,
}

/// A notebook, section group or section of the manifest.
struct Node {
    id: String,
    name: String,
    section: bool,
    children: Vec<usize>,
    pages: Vec<Value>,
}

struct PageJob {
    section: usize,
    /// Index in its section's pages.
    page: usize,
    id: String,
}

#[derive(Default)]
struct State {
    chosen: Vec<String>,
    nodes: Vec<Node>,
    /// Notebooks.
    roots: Vec<usize>,
    section_nodes: Vec<usize>,
    pages: Vec<PageJob>,
    resources: Object,
    resource_seen: HashSet<String>,
}

type NotebooksFn = Rc<dyn Fn(&[OneNoteNotebook])>;

struct Inner {
    core: Rc<Core>,
    st: RefCell<State>,
    on_listed: RefCell<Option<NotebooksFn>>,
}

type Then = Box<dyn FnOnce(&Rc<Inner>)>;
type WithItems = Box<dyn FnOnce(&Rc<Inner>, Vec<Value>)>;

/// The OneNote download.
pub struct OneNoteDownload {
    download: Download,
    inner: Rc<Inner>,
}

impl std::fmt::Debug for OneNoteDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OneNoteDownload")
    }
}

impl std::ops::Deref for OneNoteDownload {
    type Target = Download;

    fn deref(&self) -> &Download {
        &self.download
    }
}

fn graph(path_and_query: &str) -> Url {
    strict_url(&format!("https://graph.microsoft.com/v1.0{path_and_query}"))
}

impl OneNoteDownload {
    pub fn new(host: CloudHost) -> OneNoteDownload {
        let core = Core::new(host, "Microsoft Graph");
        let is_graph: crate::apiclient::HostFn = Rc::new(|url| is_https_host(url, GRAPH_HOST));
        core.client.set_hosts(is_graph.clone(), is_graph);
        OneNoteDownload {
            download: Download::new(core.clone()),
            inner: Rc::new(Inner {
                core,
                st: RefCell::new(State::default()),
                on_listed: RefCell::new(None),
            }),
        }
    }

    /// `notebooksListed`: the answer of [`Self::list_notebooks`].
    pub fn on_notebooks_listed(&self, f: impl Fn(&[OneNoteNotebook]) + 'static) {
        *self.inner.on_listed.borrow_mut() = Some(Rc::new(f));
    }

    /// The notebooks of the account (`notebooksListed` or `failed`).
    pub fn list_notebooks(&self, access_token: &str) {
        let me = &self.inner;
        me.core.begin(access_token);
        me.collect(
            graph("/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"),
            Vec::new(),
            Box::new(|me, items| {
                let mut notebooks = Vec::new();
                for v in &items {
                    let o = object_of(v);
                    let id = o.value("id").to_qstring();
                    if !id.is_empty() {
                        notebooks.push(OneNoteNotebook {
                            id,
                            name: o.value("displayName").to_qstring(),
                        });
                    }
                }
                me.core.stop_listing();
                let listener = me.on_listed.borrow().clone();
                if let Some(f) = listener {
                    f(&notebooks);
                }
            }),
        );
    }

    /// Download the notebooks with these ids (all when empty).
    pub fn start(&self, access_token: &str, notebook_ids: &[String]) {
        let me = &self.inner;
        me.core.begin(access_token);
        *me.st.borrow_mut() = State {
            chosen: notebook_ids.to_vec(),
            ..State::default()
        };
        me.collect(
            graph("/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"),
            Vec::new(),
            Box::new(|me, items| {
                {
                    let mut st = me.st.borrow_mut();
                    for v in &items {
                        let o = object_of(v);
                        let id = o.value("id").to_qstring();
                        if id.is_empty() || (!st.chosen.is_empty() && !st.chosen.contains(&id)) {
                            continue;
                        }
                        let at = st.nodes.len();
                        st.roots.push(at);
                        st.nodes.push(Node {
                            id,
                            name: o.value("displayName").to_qstring(),
                            section: false,
                            children: Vec::new(),
                            pages: Vec::new(),
                        });
                    }
                    if st.roots.is_empty() {
                        drop(st);
                        me.core.fail(
                            "not-found",
                            &tr!(
                                "CloudMessages",
                                "No OneNote notebook was found in this account."
                            ),
                        );
                        return;
                    }
                }
                me.fetch_notebook(0);
            }),
        );
    }
}

impl Inner {
    /// The items of `url`'s answer and of the pages it links to.
    fn collect(self: &Rc<Self>, url: Url, items: Vec<Value>, done: WithItems) {
        let weak = Rc::downgrade(self);
        self.core.get_json(
            url,
            Box::new(move |page| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                let mut items = items;
                if let Some(values) = page.value("value").as_array() {
                    items.extend(values.iter().cloned());
                }
                let link = page.value("@odata.nextLink").to_qstring();
                let next = Url::new(&link);
                if link.is_empty() || !is_https_host(&next, GRAPH_HOST) || items.len() >= MAX_PAGES
                {
                    if !link.is_empty() {
                        me.core
                            .warn(tr!("CloudMessages", "Not everything could be downloaded."));
                    }
                    done(&me, items);
                    return;
                }
                me.collect(next, items, done);
            }),
            None,
        );
    }

    fn fetch_notebook(self: &Rc<Self>, index: usize) {
        let (node, total, name, id) = {
            let st = self.st.borrow();
            if index >= st.roots.len() {
                drop(st);
                self.fetch_section_pages(0);
                return;
            }
            let node = st.roots[index];
            (
                node,
                st.roots.len(),
                st.nodes[node].name.clone(),
                st.nodes[node].id.clone(),
            )
        };
        self.core.emit_progress(index, total, &name);
        self.fetch_container(
            node,
            format!("/me/onenote/notebooks/{}", segment(&id)),
            0,
            Box::new(move |me| me.fetch_notebook(index + 1)),
        );
    }

    /// The sections of a notebook or a section group, then its groups (each of them the same).
    fn fetch_container(self: &Rc<Self>, node: usize, path: String, depth: usize, done: Then) {
        let url = graph(&format!("{path}/sections?%24select=id,displayName"));
        self.collect(
            url,
            Vec::new(),
            Box::new(move |me, sections| {
                {
                    let mut st = me.st.borrow_mut();
                    for v in &sections {
                        let o = object_of(v);
                        let child = st.nodes.len();
                        st.nodes.push(Node {
                            id: o.value("id").to_qstring(),
                            name: o.value("displayName").to_qstring(),
                            section: true,
                            children: Vec::new(),
                            pages: Vec::new(),
                        });
                        st.nodes[node].children.push(child);
                        st.section_nodes.push(child);
                    }
                }
                if depth >= MAX_GROUP_DEPTH {
                    done(me);
                    return;
                }
                let url = graph(&format!("{path}/sectionGroups?%24select=id,displayName"));
                me.collect(
                    url,
                    Vec::new(),
                    Box::new(move |me, groups| {
                        let queue = Rc::new(RefCell::new(VecDeque::new()));
                        {
                            let mut st = me.st.borrow_mut();
                            for v in &groups {
                                let o = object_of(v);
                                let child = st.nodes.len();
                                st.nodes.push(Node {
                                    id: o.value("id").to_qstring(),
                                    name: o.value("displayName").to_qstring(),
                                    section: false,
                                    children: Vec::new(),
                                    pages: Vec::new(),
                                });
                                st.nodes[node].children.push(child);
                                queue.borrow_mut().push_back(child);
                            }
                        }
                        me.fetch_groups(node, queue, depth, done);
                    }),
                );
            }),
        );
    }

    fn fetch_groups(
        self: &Rc<Self>,
        node: usize,
        groups: Rc<RefCell<VecDeque<usize>>>,
        depth: usize,
        done: Then,
    ) {
        let next = groups.borrow_mut().pop_front();
        let Some(group) = next else {
            done(self);
            return;
        };
        let id = self.st.borrow().nodes[group].id.clone();
        self.fetch_container(
            group,
            format!("/me/onenote/sectionGroups/{}", segment(&id)),
            depth + 1,
            Box::new(move |me| me.fetch_groups(node, groups, depth, done)),
        );
    }

    fn fetch_section_pages(self: &Rc<Self>, index: usize) {
        let node = {
            let st = self.st.borrow();
            if index >= st.section_nodes.len() {
                let none = st.pages.is_empty();
                drop(st);
                if none {
                    self.write_manifest();
                    self.core.finish();
                } else {
                    self.fetch_page(0);
                }
                return;
            }
            st.section_nodes[index]
        };
        let id = self.st.borrow().nodes[node].id.clone();
        let url = graph(&format!(
            "/me/onenote/sections/{}/pages?%24select=id,title,createdDateTime,lastModifiedDateTime,level,order,links&pagelevel=true&%24top=100",
            segment(&id)
        ));
        self.collect(
            url,
            Vec::new(),
            Box::new(move |me, pages| {
                static GUID: LazyLock<Regex> = LazyLock::new(|| {
                    // The page's GUID in OneNote's own links ("…page-id={…}&end").
                    Regex::new(r"page-id=\{?([0-9a-fA-F-]{36})").expect("valid pattern")
                });
                {
                    let mut st = me.st.borrow_mut();
                    for v in &pages {
                        let p = object_of(v);
                        let id = p.value("id").to_qstring();
                        if id.is_empty() || st.pages.len() >= MAX_PAGES {
                            continue;
                        }
                        let href = object_of(p.value("links"))
                            .value("oneNoteClientUrl")
                            .as_object()
                            .and_then(|u| u.value("href").as_str().map(str::to_owned))
                            .unwrap_or_default();
                        let guid = GUID.captures(&href).map(|m| m[1].to_lowercase());
                        let n = st.pages.len();
                        let mut page = Object::new();
                        page.insert("id", id.as_str());
                        page.insert("title", p.value("title").to_qstring());
                        page.insert("level", p.value("level").to_int());
                        page.insert("order", p.value("order").to_int());
                        page.insert("created", p.value("createdDateTime").to_qstring());
                        page.insert("modified", p.value("lastModifiedDateTime").to_qstring());
                        page.insert("file", format!("pages/{n}.html"));
                        if let Some(guid) = guid {
                            page.insert("guid", guid);
                        }
                        let at = st.nodes[node].pages.len();
                        st.pages.push(PageJob {
                            section: node,
                            page: at,
                            id,
                        });
                        st.nodes[node].pages.push(Value::Object(page));
                    }
                }
                me.fetch_section_pages(index + 1);
            }),
        );
    }

    fn fetch_page(self: &Rc<Self>, index: usize) {
        let (job_id, title, total) = {
            let st = self.st.borrow();
            if index >= st.pages.len() {
                drop(st);
                self.write_manifest();
                self.core.finish();
                return;
            }
            let job = &st.pages[index];
            let title = object_of(&st.nodes[job.section].pages[job.page])
                .value("title")
                .to_qstring();
            (job.id.clone(), title, st.pages.len())
        };
        self.core.emit_progress(index, total, &title);
        if !self.core.active() {
            return;
        }
        let request = ApiRequest::get(graph(&format!(
            "/me/onenote/pages/{}/content",
            segment(&job_id)
        )))
        .with_header("Accept", "text/html");
        let generation = self.core.generation();
        let weak = Rc::downgrade(self);
        self.core.client.send(
            request,
            Box::new(move |response| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                if !me.core.current(generation) {
                    return;
                }
                if !(200..300).contains(&response.status) {
                    if matches!(response.status, 401 | 403 | 0 | 429) {
                        me.core.fail_with(&response);
                        return;
                    }
                    me.core
                        .warn(tr!("CloudMessages", "Some pages could not be downloaded."));
                    me.fetch_page(index + 1);
                    return;
                }
                let html = brulion_qt::from_utf8(&response.body);
                me.core
                    .add_file(&format!("OneNote/pages/{index}.html"), &response.body);
                // Pictures (the full resolution when there is one) and attached files.
                let queue = Rc::new(RefCell::new(VecDeque::new()));
                me.queue_resources(&html, &queue);
                me.fetch_resources(queue, Box::new(move |me| me.fetch_page(index + 1)));
            }),
        );
    }

    /// The Graph resources a page shows, into `queue` (each address once, in the manifest too).
    fn queue_resources(&self, html: &str, queue: &Rc<RefCell<VecDeque<String>>>) {
        static IMG: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)<img\b([^>]*)>").expect("valid pattern"));
        static OBJECT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)<object\b([^>]*)>").expect("valid pattern"));
        let mut st = self.st.borrow_mut();
        for m in IMG.captures_iter(html) {
            let attrs = &m[1];
            let mut url = decode_entities(&attribute_value(attrs, "data-fullres-src"));
            let mut kind = attribute_value(attrs, "data-fullres-src-type");
            if url.is_empty() {
                url = decode_entities(&attribute_value(attrs, "src"));
                kind = attribute_value(attrs, "data-src-type");
            }
            // Only Graph's own resources (a picture of another site stays its address).
            if !url.is_empty()
                && !st.resource_seen.contains(&url)
                && is_https_host(&Url::new(&url), GRAPH_HOST)
            {
                st.resource_seen.insert(url.clone());
                let mut r = Object::new();
                r.insert("type", kind);
                st.resources.insert(url.as_str(), r);
                queue.borrow_mut().push_back(url);
            }
        }
        for m in OBJECT.captures_iter(html) {
            let attrs = &m[1];
            let url = decode_entities(&attribute_value(attrs, "data"));
            if !url.is_empty()
                && !st.resource_seen.contains(&url)
                && is_https_host(&Url::new(&url), GRAPH_HOST)
            {
                st.resource_seen.insert(url.clone());
                let mut r = Object::new();
                r.insert("type", attribute_value(attrs, "type"));
                r.insert(
                    "name",
                    decode_entities(&attribute_value(attrs, "data-attachment")),
                );
                st.resources.insert(url.as_str(), r);
                queue.borrow_mut().push_back(url);
            }
        }
    }

    fn fetch_resources(self: &Rc<Self>, queue: Rc<RefCell<VecDeque<String>>>, done: Then) {
        loop {
            let next = queue.borrow_mut().pop_front();
            let Some(url) = next else {
                done(self);
                return;
            };
            let u = Url::new(&url);
            if !is_https_host(&u, GRAPH_HOST) {
                continue; // never sent anywhere else (the page keeps the picture's address)
            }
            let request = ApiRequest::get(u).with_header("Accept", "*/*");
            let generation = self.core.generation();
            let weak = Rc::downgrade(self);
            self.core.client.send(
                request,
                Box::new(move |response| {
                    let Some(me) = weak.upgrade() else {
                        return;
                    };
                    if !me.core.current(generation) {
                        return;
                    }
                    if response.status == 401 {
                        me.core.fail_with(&response);
                        return;
                    }
                    let ok = (200..300).contains(&response.status);
                    if ok && me.core.fits(response.body.len() as i64) {
                        let mut r = object_of(me.st.borrow().resources.value(&url));
                        let mut ext = extension_for(&r.value("type").to_qstring());
                        if ext.is_empty() {
                            ext = extension_for(&response.header("content-type"));
                        }
                        let file = format!("resources/{}{ext}", me.core.files_len());
                        me.core.add_file(&format!("OneNote/{file}"), &response.body);
                        r.insert("file", file);
                        me.st.borrow_mut().resources.insert(url.as_str(), r);
                    } else if !ok {
                        me.core.warn(tr!(
                            "CloudMessages",
                            "Some pictures or files could not be downloaded."
                        ));
                    }
                    me.fetch_resources(queue, done);
                }),
            );
            return;
        }
    }

    fn node_json(&self, node: usize, depth: usize) -> Value {
        let st = self.st.borrow();
        let n = &st.nodes[node];
        let mut o = Object::new();
        o.insert("id", n.id.as_str());
        o.insert("name", n.name.as_str());
        if n.section {
            o.insert("pages", n.pages.clone());
            return Value::Object(o);
        }
        let children = n.children.clone();
        let sections_and_groups: Vec<(bool, usize)> = children
            .into_iter()
            .map(|c| (st.nodes[c].section, c))
            .collect();
        drop(st);
        let mut sections = Vec::new();
        let mut groups = Vec::new();
        for (section, c) in sections_and_groups {
            if section {
                sections.push(self.node_json(c, depth + 1));
            } else if depth < MAX_GROUP_DEPTH + 1 {
                groups.push(self.node_json(c, depth + 1));
            }
        }
        o.insert("sections", sections);
        o.insert("groups", groups);
        Value::Object(o)
    }

    fn write_manifest(&self) {
        let roots = self.st.borrow().roots.clone();
        let notebooks: Vec<Value> = roots.iter().map(|&r| self.node_json(r, 0)).collect();
        let mut manifest = Object::new();
        manifest.insert("brulion", "onenote-export");
        manifest.insert("version", 1);
        manifest.insert("notebooks", notebooks);
        manifest.insert("resources", self.st.borrow().resources.clone());
        self.core.prepend_file(
            "OneNote/onenote.json",
            to_json(&Value::Object(manifest), JsonFormat::Compact).as_bytes(),
        );
    }
}
