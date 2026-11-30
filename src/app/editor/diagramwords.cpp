#include "diagramwords.h"

#include <QCoreApplication>

#include <cmath>
#include <limits>

using namespace Qt::StringLiterals;

namespace brulion::editor {

// (The words in the QML items' translation contexts, written out for lupdate: they were theirs
// first, and one translation serves both.)

ChartRead readChart(const QString &source, const QVariantMap &data)
{
    ChartRead out;
    const chart::SpecResult spec = chart::parseSpec(source);
    out.spec = spec.spec;
    if (spec.error) {
        out.message = spec.error->message();
    } else if (!data.value(u"ok"_s).toBool()) {
        out.message = data.value(u"error"_s).toString();
        if (out.message.isEmpty())
            out.message = QCoreApplication::translate("brulion::editor::ChartView", "The chart is being prepared.");
    } else {
        out.numbers = chartDataFromMap(data);
        if (out.numbers.series.isEmpty())
            out.message = QCoreApplication::translate("brulion::editor::ChartView", "There are no numbers to draw.");
    }
    return out;
}

chart::Data chartDataFromMap(const QVariantMap &map)
{
    chart::Data out;
    out.labels = map.value(u"labels"_s).toStringList();
    if (out.labels.size() > chart::limits::MaxPoints)
        return {};
    out.labelsName = map.value(u"labelsName"_s).toString();
    const QVariantList series = map.value(u"series"_s).toList();
    for (qsizetype s = 0; s < series.size() && s < chart::limits::MaxSeries; ++s) {
        const QVariantMap m = series.at(s).toMap();
        chart::Series serie;
        serie.name = m.value(u"name"_s).toString();
        const QVariantList values = m.value(u"values"_s).toList();
        serie.values.reserve(out.labels.size());
        for (qsizetype i = 0; i < out.labels.size(); ++i) {
            const QVariant v = values.value(i); // missing: a gap
            bool ok = false;
            const double d = v.isNull() ? 0 : v.toDouble(&ok);
            serie.values.append(ok && std::isfinite(d) ? d : std::numeric_limits<double>::quiet_NaN());
        }
        out.series.append(std::move(serie));
    }
    return out;
}

QString mermaidErrorMessage(const diagram::Error &error, const QString &typeName)
{
    const QString line = QString::number(error.line);
    switch (error.code) {
    case diagram::Error::Code::Empty: return QCoreApplication::translate("brulion::editor::MermaidView", "The diagram is empty.");
    case diagram::Error::Code::UnknownType:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: the diagram does not start with a Mermaid type (graph, "
                                                     "flowchart, sequenceDiagram, pie…).")
                .arg(line);
    case diagram::Error::Code::Unsupported:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Brulion does not draw “%1” diagrams yet: this is their source.")
                .arg(typeName);
    case diagram::Error::Code::Syntax:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: cannot read “%2”.").arg(line, error.detail);
    case diagram::Error::Code::UnterminatedText:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: a quote or a bracket is not closed.").arg(line);
    case diagram::Error::Code::UnexpectedEnd:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: “end” without a block to close.").arg(line);
    case diagram::Error::Code::UnclosedBlock:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: this block has no “end”.").arg(line);
    case diagram::Error::Code::InvalidValue:
        return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: “%2” is not a number.").arg(line, error.detail);
    case diagram::Error::Code::NoData:
        return QCoreApplication::translate("brulion::editor::MermaidView", "The chart has no value above zero.");
    case diagram::Error::Code::TooLarge: {
        QString text;
        if (error.detail == u"nodes")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 nodes").arg(diagram::limits::MaxNodes);
        else if (error.detail == u"links")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 links").arg(diagram::limits::MaxEdges);
        else if (error.detail == u"subgraphs")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 subgraphs").arg(diagram::limits::MaxClusters);
        else if (error.detail == u"nesting")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "blocks nested more than %1 deep")
                           .arg(diagram::limits::MaxNesting);
        else if (error.detail == u"participants")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 participants")
                           .arg(diagram::limits::MaxParticipants);
        else if (error.detail == u"messages")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 messages and notes")
                           .arg(diagram::limits::MaxMessages);
        else if (error.detail == u"statements")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 statements").arg(diagram::limits::MaxStatements);
        else if (error.detail == u"size")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "larger than %1 pixels")
                           .arg(int(diagram::limits::MaxSceneExtent));
        else if (error.detail == u"slices")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 slices").arg(diagram::limits::MaxSlices);
        else if (error.detail == u"source")
            text = QCoreApplication::translate("brulion::editor::MermaidView", "more than %1 kB of text")
                           .arg(diagram::limits::MaxSourceBytes / 1024);
        else
            text = QCoreApplication::translate("brulion::editor::MermaidView", "too many long links");
        return error.line > 0
                       ? QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: the diagram is too large to draw (%2).")
                                 .arg(line, text)
                       : QCoreApplication::translate("brulion::editor::MermaidView", "The diagram is too large to draw (%1).").arg(text);
    }
    }
    return QCoreApplication::translate("brulion::editor::MermaidView", "Line %1: cannot read the diagram.").arg(line);
}

QString mermaidName(const diagram::Result &result)
{
    if (!result.scene.title.isEmpty())
        return result.scene.title;
    switch (result.kind) {
    case diagram::Kind::Flowchart: return QCoreApplication::translate("brulion::editor::MermaidView", "Flowchart");
    case diagram::Kind::Sequence: return QCoreApplication::translate("brulion::editor::MermaidView", "Sequence diagram");
    case diagram::Kind::Pie: return QCoreApplication::translate("brulion::editor::MermaidView", "Pie chart");
    case diagram::Kind::Unsupported:
    case diagram::Kind::Unknown: break;
    }
    return QCoreApplication::translate("brulion::editor::MermaidView", "Diagram");
}

} // namespace brulion::editor
