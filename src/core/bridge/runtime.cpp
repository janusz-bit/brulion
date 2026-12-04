#include "bridge/runtime.h"

#include "bridge/qstring.h"
#include "brulion-bridge/runtime.rs.h"

namespace brulion::bridge {

void installRust()
{
    rs::init();
}

QString rustVersion()
{
    return toQString(rs::rust_version());
}

QString rustTarget()
{
    return toQString(rs::rust_target());
}

} // namespace brulion::bridge
