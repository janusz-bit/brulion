// Factories of the built-in exporters. Internal to the io module.
#pragma once

#include "io/exporter.h"

#include <memory>

namespace brulion::io::detail {

std::unique_ptr<Exporter> makeMarkdownZipExporter();
std::unique_ptr<Exporter> makeObsidianZipExporter();
std::unique_ptr<Exporter> makeLogseqZipExporter();
std::unique_ptr<Exporter> makeHtmlSiteExporter();
std::unique_ptr<Exporter> makeHtmlSingleExporter();
std::unique_ptr<Exporter> makePdfExporter();
/// Adds `exporter` to exporters() after the one with id `after` (at the end when there is none),
/// unless one of its id is there (the paper library's exporters: registerPaperExporters()).
void registerExporter(std::unique_ptr<Exporter> exporter, QStringView after);
std::unique_ptr<Exporter> makeDocxExporter();
std::unique_ptr<Exporter> makePandocExporter();
std::unique_ptr<Exporter> makeJsonExporter();
std::unique_ptr<Exporter> makeIcsExporter();
std::unique_ptr<Exporter> makeOpmlExporter();
std::unique_ptr<Exporter> makeTasksCsvExporter();

/// "<name>-<date><extension>" like the other exporters, without parsing the notes again (the
/// paper documents' names).
QString paperFileName(const ExportInput &input, const QString &extension);

/// runExport()'s cleaning of the input (paths normalised, ignored and duplicate files dropped).
ExportInput cleanExportInput(const ExportInput &input);

/// cleanExportInput() and, for the documents (`exporterId` "html-site", "html-single", "pdf",
/// "docx", "pandoc"), the macros of extensions replaced by what they show (ExportInput::macroTexts).
ExportInput prepareExportInput(const QString &exporterId, const ExportInput &input);

/// The files of the "html-site" export (htmlSiteFiles()) of a prepared input.
QList<FileEntry> htmlSiteEntries(const ExportInput &input, const HtmlSiteOptions &options);

} // namespace brulion::io::detail
