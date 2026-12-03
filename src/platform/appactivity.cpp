#include "appactivity.h"

namespace brulion::platform {

AppActivity &AppActivity::instance()
{
    static AppActivity activity;
    return activity;
}

void AppActivity::setState(Qt::ApplicationState state)
{
    if (state == m_state)
        return;
    const bool wasActive = isActive();
    m_state = state;
    Q_EMIT stateChanged(state);
    if (isActive() != wasActive)
        Q_EMIT activeChanged(isActive());
}

} // namespace brulion::platform

// Its moc here, not in brulion_platform's one moc file (AUTOMOC's mocs_compilation.cpp), which the
// app's entry links for any of the library's QObjects (docs/ATRAMENT.md, E1).
#include "moc_appactivity.cpp"
