// brulion-core-probe-reached: the core as the app uses it at a notebook's opening (docs/ATRAMENT.md
// "M5 in the browser", step 1, the lower side): reachTheCore() (reach.cpp) in a QtCore program,
// so the linker keeps what the app reaches and drops the rest, unlike brulion-core-probe (every
// function kept). Measured by scripts/web-core-probe.sh.
#include "reach.h"

#include <QCoreApplication>

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    return reachTheCore();
}
