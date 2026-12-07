//! Airtable's REST API with a personal access token (`AirtableDownload`; scopes
//! `data.records:read` and `schema.bases:read`): `GET /v0/meta/bases`,
//! `/v0/meta/bases/{base}/tables`, the records of the chosen tables (pageSize 100, offset paging;
//! at most 5 requests a second), then the attachments. The files: `airtable.json` (the io
//! module's "airtable" bundle) and `_attachments/<hash>/<name>`.
//!
//! The token goes to api.airtable.com only; the attachments' hosts
//! (*.airtableusercontent.com, dl.airtable.com) get none.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use brulion_qt::simplified;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::http::TransportResponse;
use brulion_tr::tr;

use crate::apiclient::{ApiRequest, CloudHost, HostFn, is_https_domain, is_https_host};
use crate::download::{Core, Download, attachment_input_path, insert_defined, object_of, segment};

const API: &str = "api.airtable.com";

/// A base of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirtableBase {
    pub id: String,
    pub name: String,
}

/// A table of a base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirtableTable {
    pub id: String,
    pub name: String,
    pub fields: usize,
}

/// A table being downloaded: what the schema says and the records so far.
struct TableJob {
    meta: Object,
    records: Vec<Value>,
}

#[derive(Default)]
struct State {
    base_id: String,
    base_name: String,
    tables: Vec<TableJob>,
    bases: Vec<AirtableBase>,
}

type BasesFn = Rc<dyn Fn(&[AirtableBase])>;
type TablesFn = Rc<dyn Fn(&str, &[AirtableTable])>;

struct Inner {
    core: Rc<Core>,
    st: RefCell<State>,
    on_bases: RefCell<Option<BasesFn>>,
    on_tables: RefCell<Option<TablesFn>>,
}

/// `(url, file name)` of an attachment.
type FileJob = (String, String);

pub struct AirtableDownload {
    download: Download,
    inner: Rc<Inner>,
}

impl std::fmt::Debug for AirtableDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AirtableDownload")
    }
}

impl std::ops::Deref for AirtableDownload {
    type Target = Download;

    fn deref(&self) -> &Download {
        &self.download
    }
}

fn url(text: &str) -> Url {
    Url::parse(text, ParsingMode::Tolerant)
}

impl AirtableDownload {
    pub fn new(host: CloudHost) -> AirtableDownload {
        let core = Core::new(host, "Airtable");
        let allowed: HostFn = Rc::new(|u| {
            is_https_host(u, API)
                || is_https_domain(u, "airtableusercontent.com")
                || is_https_host(u, "dl.airtable.com")
        });
        let authorized: HostFn = Rc::new(|u| is_https_host(u, API));
        core.client.set_hosts(allowed, authorized);
        core.client.set_spacing_ms(220); // Airtable: 5 requests a second per base
        AirtableDownload {
            download: Download::new(core.clone()),
            inner: Rc::new(Inner {
                core,
                st: RefCell::new(State::default()),
                on_bases: RefCell::new(None),
                on_tables: RefCell::new(None),
            }),
        }
    }

    /// `basesListed`: the answer of [`Self::list_bases`].
    pub fn on_bases_listed(&self, f: impl Fn(&[AirtableBase]) + 'static) {
        *self.inner.on_bases.borrow_mut() = Some(Rc::new(f));
    }

    /// `tablesListed(baseId, tables)`: the answer of [`Self::list_tables`].
    pub fn on_tables_listed(&self, f: impl Fn(&str, &[AirtableTable]) + 'static) {
        *self.inner.on_tables.borrow_mut() = Some(Rc::new(f));
    }

    pub fn list_bases(&self, token: &str) {
        let me = &self.inner;
        me.core.begin(token.trim());
        me.st.borrow_mut().bases.clear();
        me.list_bases_page(String::new());
    }

    pub fn list_tables(&self, token: &str, base_id: &str) {
        let me = &self.inner;
        me.core.begin(token.trim());
        let weak = Rc::downgrade(me);
        let base = base_id.to_owned();
        let failing = Rc::downgrade(me);
        me.core.get_json(
            url(&format!(
                "https://api.airtable.com/v0/meta/bases/{}/tables",
                segment(base_id)
            )),
            Box::new(move |o| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                let tables: Vec<AirtableTable> = o
                    .value("tables")
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|v| {
                                let t = object_of(v);
                                AirtableTable {
                                    id: t.value("id").to_qstring(),
                                    name: t.value("name").to_qstring(),
                                    fields: t.value("fields").as_array().map_or(0, Vec::len),
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                me.core.stop_listing();
                let listener = me.on_tables.borrow().clone();
                if let Some(f) = listener {
                    f(&base, &tables);
                }
            }),
            Some(Box::new(move |r| {
                if let Some(me) = failing.upgrade() {
                    me.fail_airtable(r);
                }
            })),
        );
    }

    /// Download the tables (all of the base when empty).
    pub fn start(&self, token: &str, base_id: &str, base_name: &str, table_ids: &[String]) {
        let me = &self.inner;
        me.core.begin(token.trim());
        *me.st.borrow_mut() = State {
            base_id: base_id.to_owned(),
            base_name: base_name.to_owned(),
            ..State::default()
        };
        let weak = Rc::downgrade(me);
        let failing = Rc::downgrade(me);
        let chosen = table_ids.to_vec();
        me.core.get_json(
            url(&format!(
                "https://api.airtable.com/v0/meta/bases/{}/tables",
                segment(base_id)
            )),
            Box::new(move |o| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                {
                    let mut st = me.st.borrow_mut();
                    for v in o.value("tables").as_array().into_iter().flatten() {
                        let t = object_of(v);
                        if chosen.is_empty() || chosen.contains(&t.value("id").to_qstring()) {
                            let mut meta = Object::new();
                            for key in ["id", "name", "primaryFieldId", "fields"] {
                                insert_defined(&mut meta, key, t.value(key));
                            }
                            st.tables.push(TableJob {
                                meta,
                                records: Vec::new(),
                            });
                        }
                    }
                    if st.tables.is_empty() {
                        drop(st);
                        me.core.fail(
                            "not-found",
                            &tr!("CloudMessages", "The base has no table Brulion could read."),
                        );
                        return;
                    }
                }
                me.fetch_records(0, String::new());
            }),
            Some(Box::new(move |r| {
                if let Some(me) = failing.upgrade() {
                    me.fail_airtable(r);
                }
            })),
        );
    }
}

impl Inner {
    fn fail_airtable(&self, response: &TransportResponse) {
        let error = match parse(&response.body) {
            Ok(Value::Object(o)) => object_of(o.value("error")),
            _ => Object::new(),
        };
        let kind = error.value("type").to_qstring();
        if response.status == 401 || kind == "AUTHENTICATION_REQUIRED" {
            self.core.fail(
                "unauthorized",
                &tr!(
                    "CloudMessages",
                    "Airtable did not accept the token. Create a personal access token with the scopes data.records:read and schema.bases:read."
                ),
            );
            return;
        }
        if response.status == 403 || kind == "INVALID_PERMISSIONS_OR_MODEL_NOT_FOUND" {
            self.core.fail(
                "forbidden",
                &tr!(
                    "CloudMessages",
                    "The token may not read this base: add the base to the token's access and the scopes data.records:read and schema.bases:read."
                ),
            );
            return;
        }
        self.core.fail_with(response);
    }

    /// One page of the account's bases (`offset` of the one before), until there is no more.
    fn list_bases_page(self: &Rc<Self>, offset: String) {
        let mut address = "https://api.airtable.com/v0/meta/bases".to_owned();
        if !offset.is_empty() {
            address.push_str("?offset=");
            address.push_str(&segment(&offset));
        }
        let weak = Rc::downgrade(self);
        let failing = Rc::downgrade(self);
        self.core.get_json(
            url(&address),
            Box::new(move |o| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                let more = o.value("offset").to_qstring();
                let count = {
                    let mut st = me.st.borrow_mut();
                    for v in o.value("bases").as_array().into_iter().flatten() {
                        let b = object_of(v);
                        st.bases.push(AirtableBase {
                            id: b.value("id").to_qstring(),
                            name: b.value("name").to_qstring(),
                        });
                    }
                    st.bases.len()
                };
                if !more.is_empty() && count < 2000 {
                    me.list_bases_page(more);
                    return;
                }
                me.core.stop_listing();
                let bases = me.st.borrow().bases.clone();
                let listener = me.on_bases.borrow().clone();
                if let Some(f) = listener {
                    f(&bases);
                }
            }),
            Some(Box::new(move |r| {
                if let Some(me) = failing.upgrade() {
                    me.fail_airtable(r);
                }
            })),
        );
    }

    fn fetch_records(self: &Rc<Self>, table: usize, offset: String) {
        let (count, name, base, id) = {
            let st = self.st.borrow();
            if table >= st.tables.len() {
                drop(st);
                self.bundle_and_attachments();
                return;
            }
            let meta = &st.tables[table].meta;
            (
                st.tables.len(),
                meta.value("name").to_qstring(),
                st.base_id.clone(),
                meta.value("id").to_qstring(),
            )
        };
        self.core.emit_progress(table, count, &name);
        let mut address = format!(
            "https://api.airtable.com/v0/{}/{}?pageSize=100",
            segment(&base),
            segment(&id)
        );
        if !offset.is_empty() {
            address.push_str("&offset=");
            address.push_str(&segment(&offset));
        }
        let weak = Rc::downgrade(self);
        let failing = Rc::downgrade(self);
        self.core.get_json(
            url(&address),
            Box::new(move |o| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                let more = o.value("offset").to_qstring();
                let records = {
                    let mut st = me.st.borrow_mut();
                    let records = &mut st.tables[table].records;
                    records.extend(o.value("records").as_array().into_iter().flatten().cloned());
                    records.len()
                };
                if !more.is_empty() && records < 100_000 {
                    me.fetch_records(table, more);
                } else {
                    me.fetch_records(table + 1, String::new());
                }
            }),
            Some(Box::new(move |r| {
                if let Some(me) = failing.upgrade() {
                    me.fail_airtable(r);
                }
            })),
        );
    }

    /// The bundle, then the attachments of every record.
    fn bundle_and_attachments(self: &Rc<Self>) {
        let mut queue: VecDeque<FileJob> = VecDeque::new();
        let bundle = {
            let st = self.st.borrow();
            let mut tables: Vec<Value> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for t in &st.tables {
                let mut table = t.meta.clone();
                table.insert("records", t.records.clone());
                tables.push(Value::Object(table));
                // (In the order the fields are in: the C++ walks a hash set.)
                let mut attachment_fields: Vec<String> = Vec::new();
                for f in t.meta.value("fields").as_array().into_iter().flatten() {
                    let f = object_of(f);
                    if f.value("type").to_qstring() == "multipleAttachments" {
                        let name = f.value("name").to_qstring();
                        if !attachment_fields.contains(&name) {
                            attachment_fields.push(name);
                        }
                    }
                }
                for r in &t.records {
                    let fields = object_of(object_of(r).value("fields"));
                    for name in &attachment_fields {
                        for a in fields.value(name).as_array().into_iter().flatten() {
                            let a = object_of(a);
                            let address = a.value("url").to_qstring();
                            if !address.is_empty() && seen.insert(address.clone()) {
                                let mut file = simplified(&a.value("filename").to_qstring());
                                file.retain(|c| c != '(' && c != ')');
                                queue.push_back((address, file));
                            }
                        }
                    }
                }
            }
            let mut base = Object::new();
            base.insert("id", st.base_id.as_str());
            base.insert("name", st.base_name.as_str());
            base.insert("tables", tables);
            let mut bundle = Object::new();
            bundle.insert("brulion", "airtable-export");
            bundle.insert("version", 1);
            bundle.insert("bases", vec![Value::Object(base)]);
            bundle
        };
        self.core.add_file(
            "airtable.json",
            to_json(&Value::Object(bundle), JsonFormat::Compact).as_bytes(),
        );
        self.fetch_attachments(Rc::new(RefCell::new(queue)));
    }

    fn fetch_attachments(self: &Rc<Self>, queue: Rc<RefCell<VecDeque<FileJob>>>) {
        loop {
            let next = queue.borrow_mut().pop_front();
            let Some((address, name)) = next else {
                self.core.finish();
                return;
            };
            let target = url(&address);
            if !self.core.client.allowed(&target) {
                continue;
            }
            let generation = self.core.generation();
            let weak = Rc::downgrade(self);
            self.core.client.send(
                ApiRequest::get(target),
                Box::new(move |response| {
                    let Some(me) = weak.upgrade() else {
                        return;
                    };
                    if !me.core.current(generation) {
                        return;
                    }
                    let ok = (200..300).contains(&response.status);
                    if ok && me.core.fits(response.body.len() as i64) {
                        me.core
                            .add_file(&attachment_input_path(&address, &name), &response.body);
                    } else if !ok {
                        me.core.warn(tr!(
                            "CloudMessages",
                            "Some attachments could not be downloaded; their addresses were kept."
                        ));
                    }
                    me.fetch_attachments(queue);
                }),
            );
            return;
        }
    }
}
