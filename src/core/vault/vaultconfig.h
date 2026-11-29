// `.brulion/config.json` — vault settings shared between devices (docs/SYNTAX.md §1).
//
//   parseVaultConfig(json)            -> ParsedVaultConfig{config, raw, warnings}
//   serializeVaultConfig(cfg, raw)    -> indented JSON; unknown keys of `raw` are preserved
//   vaultConfigToJson(cfg)            -> the known keys only
//   sameVaultConfig(a, b)             -> field-wise equality (VaultConfig has no operator==)
//
// Missing keys and keys with invalid values fall back to the VaultConfig defaults (one warning
// per invalid value); invalid JSON or a non-object yields the defaults plus a warning. Unknown
// keys are kept so a newer Brulion on another device does not lose its settings when this
// device saves the file. `weekStartsOn` uses the JavaScript convention of the v1 app
// (0 = Sunday, 1 = Monday, … 6 = Saturday); 7 is accepted as Sunday too. `journalMode` /
// `pageMode` are "outline" or "document" (VaultConfig::journalMode / pageMode, the note modes of
// markdown/notemode.h; case-insensitive when read). `flashcards` is an object of the plugin's card
// settings (FlashcardsConfig, docs/SYNTAX.md §15 "Settings of the cards"): written only with the
// values that differ from the defaults, its unknown keys kept. `themePage` is the notebook's theme
// page (a Markdown file's vault path, docs/SYNTAX.md §13 "Theme pages"), written only while it is set.
#pragma once

#include "types.h"

#include <QByteArray>
#include <QByteArrayView>
#include <QJsonObject>
#include <QStringList>
#include <QVariantMap>

namespace brulion {

/// ".brulion/config.json" — the vault path of the settings file.
QString vaultConfigPath();
/// ".brulion/dictionary.txt" — the notebook's personal dictionary: one word per line
/// (docs/UI.md "Spell checking"), synced as a set of words (sync::mergeWordSet3()).
QString vaultDictionaryPath();
/// The files of the settings folder (`.brulion/`) a notebook tracks and syncs — its settings and its
/// dictionary; the folder's other files (the encryption key, device state) stay where they are.
/// Vault::files() lists none of them.
const QList<VaultPath> &notebookSettingsFiles();
/// The words of a dictionary file: one per line, trimmed, blank lines, duplicates and lines over 100
/// characters left out, sorted by code point (letter case counts: "Kraków" and "kraków" are two).
QStringList parseDictionary(QStringView text);
/// `words` as a dictionary file: parseDictionary()'s rules, one word per line ending in "\n".
QString serializeDictionary(const QStringList &words);
bool isNotebookSettingsFile(const VaultPath &path);
/// ".brulion/comments" — the folder of a shared notebook's comments, one file each (docs/SYNTAX.md
/// "Comments").
QString commentsFolder();
/// The comments folder or a `.md` file right in it: tracked and synced as the notebook's, though
/// hidden (never a page, never indexed: paths::isIgnored()).
bool isCommentPath(const VaultPath &path);

struct ParsedVaultConfig {
    VaultConfig config;   ///< defaults merged with the valid values of the file
    QJsonObject raw;      ///< the whole JSON object incl. unknown keys ({} when invalid)
    QStringList warnings; ///< human-readable problems (English; logged by the Vault)
};

/// Parse config.json text (a leading UTF-8 BOM is ignored).
ParsedVaultConfig parseVaultConfig(QByteArrayView json);

/// The known keys of `config` (normalised; invalid values replaced by the defaults).
QJsonObject vaultConfigToJson(const VaultConfig &config);

/// `raw` with the known keys replaced by `config`'s values, as indented JSON ending in "\n".
QByteArray serializeVaultConfig(const VaultConfig &config, const QJsonObject &raw = {});

/// True when every field of `a` equals the one of `b`.
bool sameVaultConfig(const VaultConfig &a, const VaultConfig &b);

/// `tags` as the flashcards' tags: without "#", lower case, no white space inside, no duplicates.
QStringList normalizeFlashcardTags(const QStringList &tags);

/// The notebook's flashcard settings as the flashcards extension takes them (its params / ctx.args):
/// tags (one text, only when the notebook sets any: else the host's own) and the plugin's card
/// settings (docs/SYNTAX.md §15 "Settings of the cards").
QVariantMap flashcardsSettings(const FlashcardsConfig &config);

/// Sets the keys of `values` (the "flashcards" object's: tags as a text or a list, the separators
/// and the end marker as texts, the cloze kinds and foldersAsDecks as booleans) in `config`.
/// False, with `config` unchanged, for an unknown key or a value that cannot be used.
bool applyFlashcardsConfig(FlashcardsConfig &config, const QVariantMap &values);

/// True when `format` (Qt QDate format) gives distinct names for distinct days, months and
/// years — a format without day/month/year fields would put every journal into one file.
bool isUsableJournalFormat(const QString &format);

} // namespace brulion
