// What the diagram blocks read and say apart from drawing them — a ```chart's spec, numbers and
// reason when there are none, a ```mermaid's error and name —, for the QML items (ChartView,
// MermaidView) and the editor drawn by Atrament alike, in the editor's model (no Qt Quick:
// docs/ATRAMENT.md "M5, step 2"). Their words keep the QML items' translation contexts, so one
// translation serves both.
#pragma once

#include "chart/chart.h"
#include "diagram/diagram.h"

#include <QString>
#include <QVariantMap>

namespace brulion::editor {

// A ```chart read: its spec, the numbers BlockListModel resolved (`data`: ok, error, labels,
// series), and why nothing is drawn ("": it is).
struct ChartRead {
    chart::Spec spec;
    chart::Data numbers;
    QString message;
};
ChartRead readChart(const QString &source, const QVariantMap &data);
// BlockListModel's chart data as numbers (a missing value: a gap).
chart::Data chartDataFromMap(const QVariantMap &map);

// A ```mermaid's error in the UI's language, and what the diagram is called (its title, else its
// kind).
QString mermaidErrorMessage(const diagram::Error &error, const QString &typeName);
QString mermaidName(const diagram::Result &result);

} // namespace brulion::editor
