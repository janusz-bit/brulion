# appupdate — is a newer Brulion released? Versions, GitHub's answer about the latest release and
# the request for it (ARCHITECTURE.md; the message: shell/appupdates.h). A facade over
# brulion-appupdate (Rust, docs/RUST.md): the module changes in rust/crates only; UpdateChecker is
# the host that owns the network.
brulion_add_core_module(appupdate
    SOURCES
        appupdate.h appupdate.cpp
    QT Network
    RUST)
