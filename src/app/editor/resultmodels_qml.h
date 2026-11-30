// The QML types made in QML of the editor's result models (QueryBlockView's QueryResults,
// DatabaseView's ViewResults): QueryResultModel and ViewResultModel with QML's parser status — no run
// while QML sets their properties, one when it is done (beginSetup / finishSetup). The models
// themselves link no QtQml (docs/ATRAMENT.md "M5, step 2"): the editor drawn by Atrament makes them
// in C++ and calls the two itself. Under their own names in QML (QueryResultModel and
// ViewResultModel are uncreatable there: one made without the parser status would run on every
// property set).
#pragma once

#include "queryresultmodel.h"
#include "viewresultmodel.h"

#include <QQmlParserStatus>

namespace brulion::editor {

class QueryResults : public QueryResultModel, public QQmlParserStatus {
    Q_OBJECT
    Q_INTERFACES(QQmlParserStatus)
public:
    explicit QueryResults(QObject *parent = nullptr) : QueryResultModel(parent) { }
    void classBegin() override { beginSetup(); }
    void componentComplete() override { finishSetup(); }
};

class ViewResults : public ViewResultModel, public QQmlParserStatus {
    Q_OBJECT
    Q_INTERFACES(QQmlParserStatus)
public:
    explicit ViewResults(QObject *parent = nullptr) : ViewResultModel(parent) { }
    void classBegin() override { beginSetup(); }
    void componentComplete() override { finishSetup(); }
};

} // namespace brulion::editor
