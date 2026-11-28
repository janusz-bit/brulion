#include "notebook/reviewlog.h"

#include "vault/vault.h"

#include <algorithm>

namespace brulion::notebook {

QList<fsrsfit::Review> reviewLog(Vault &vault)
{
    QList<fsrsfit::Review> log;
    for (const FileStat &f : vault.files()) {
        if (fsrsfit::isLogPath(f.path))
            log += fsrsfit::parseLog(vault.readText(f.path));
    }
    return log;
}

fsrsfit::Weights notebookWeights(const FlashcardsConfig &config)
{
    fsrsfit::Weights w = fsrsfit::defaultWeights();
    if (config.fsrsWeights.size() == fsrsfit::ParamCount)
        std::copy(config.fsrsWeights.cbegin(), config.fsrsWeights.cend(), w.begin());
    return w;
}

} // namespace brulion::notebook
