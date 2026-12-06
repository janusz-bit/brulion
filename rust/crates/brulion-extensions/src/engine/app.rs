//! `brulion.app` (`appapi.h`; docs/EXTENSIONS.md "The app (`brulion.app`)"): the app as extensions
//! see and change it. Its functions come with the app API's port; until then the table is empty.

use std::rc::Rc;

use mlua::Table;

use super::Shared;

/// Installs the functions of `brulion.app` for `extension` into `app`.
pub(crate) fn install(_sh: &Rc<Shared>, _extension: &str, _app: &Table) -> mlua::Result<()> {
    Ok(())
}
