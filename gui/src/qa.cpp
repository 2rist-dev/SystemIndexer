
// Built only with --features qa. Exercises the actual window and Qt event loop.
// Test scenarios live in tests/desktop.py. A production executable exposes no driver.
#include <QtCore/QFile>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QTimer>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QJsonArray>
#include <QtCore/QTextStream>
#include <QtGui/QGuiApplication>
#include <QtGui/QInputMethodEvent>
#include <QtGui/QKeySequence>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <QtQml/QQmlExpression>
#include <QtQml/QQmlEngine>
#include <QtTest/qtestkeyboard.h>
#include <QtTest/qtestmouse.h>

namespace {
QQuickItem* find(QQuickItem *item, const QString &name) {
    if (!item || !item->isVisible()) return nullptr;
    if (item->objectName()==name) return item;
    for (auto *child : item->childItems())
        if (auto *matched=find(child,name)) return matched;
    return nullptr;
}

class Runner:public QObject {
    QQuickWindow *window;
    QDir dir;
    QJsonArray steps;
    int index=0;
    QElapsedTimer waiting;
    QElapsedTimer measure;
    QFile log;
public:
    Runner(QQuickWindow *w, const QString &path): QObject(w),window(w),dir(path),log(dir.filePath("events.log")) {
        QFile spec(dir.filePath("steps.json"));
        if (!spec.open(QIODevice::ReadOnly) || !log.open(QIODevice::WriteOnly|QIODevice::Truncate)) {
            QTimer::singleShot(0,qApp,[]{qApp->exit(3);});return;
        }
        steps=QJsonDocument::fromJson(spec.readAll()).array();
        waiting.start();
        next(280);
    }
    void report(const QString &message) {
        log.write((message+"\n").toUtf8());log.flush();
    }
    void next(int ms) { QTimer::singleShot(ms,this,[this]{step();}); }
    void fail(const QString &message) {
        report("FAIL "+QString::number(index)+" "+message);QCoreApplication::exit(4);
    }
    QVariant evaluate(const QString &s) {
        QQmlExpression expr(QQmlEngine::contextForObject(window),window,s);
        QVariant v=expr.evaluate();
        if(expr.hasError()) report("ERROR "+expr.error().toString());
        return v;
    }
    void step(){
        if(index>=steps.size()){report("PASS");QCoreApplication::quit();return;}
        QJsonObject action=steps.at(index).toObject();
        if(action.contains("until")){
            const auto condition=action["until"].toString();
            if(!evaluate(condition).toBool()){
                if(waiting.elapsed()>action.value("timeout").toInt(16000)){fail("timeout "+condition);return;}
                next(action.value("poll").toInt(75));return;
            }
        }
        if(action.contains("size")){
            const auto dim=action["size"].toArray();
            window->resize(dim[0].toInt(),dim[1].toInt());
        }
        if(action.contains("click")){
            const auto id=action["click"].toString();
            QQuickItem *item=find(window->contentItem(),id);
            if(!item || !item->isEnabled()){fail("missing or disabled "+id);return;}
            const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2)).toPoint();
            if(!QRect(0,0,window->width(),window->height()).contains(point)){fail("offscreen "+id);return;}
            if(action["double"].toBool()) QTest::mouseDClick(window,Qt::LeftButton,Qt::NoModifier,point);
            else QTest::mouseClick(window,action["right"].toBool()?Qt::RightButton:Qt::LeftButton,action["ctrl"].toBool()?Qt::ControlModifier:Qt::NoModifier,point);
        }
        if(action.contains("key")) QTest::keySequence(window,QKeySequence::fromString(action["key"].toString()));
        if(action.contains("text")){
            auto *target=window->focusObject();
            if(!target){fail("no active input");return;}
            QInputMethodEvent event;
            event.setCommitString(action["text"].toString());
            QGuiApplication::sendEvent(target,&event);
        }
        if(action.contains("startMeasure")) measure.start();
        if(action.contains("eval")) evaluate(action["eval"].toString());
        if(action.contains("endMeasure")){
            if(!measure.isValid() || window->grabWindow().isNull()){fail("measure render");return;}
            report("MEASURE "+action["endMeasure"].toString()+" "+QString::number(measure.nsecsElapsed()/1000000.0,'f',3));
            measure.invalidate();
        }
        if(action.contains("assert")&&!evaluate(action["assert"].toString()).toBool()){fail(action["assert"].toString());return;}
        if(action.contains("image")){
            const auto img=window->grabWindow();
            if(img.isNull()||!img.save(dir.filePath(action["image"].toString()+".png"))){fail("capture");return;}
        }
        report(QString::number(index)+" "+QString::fromUtf8(QJsonDocument(action).toJson(QJsonDocument::Compact))+
            " focus="+(window->focusObject()?window->focusObject()->objectName():"-")+
            " "+evaluate("JSON.stringify([mode, busy, rows.length, problem, indexError])").toString());
        ++index;waiting.restart();next(action.value("wait").toInt(140));
    }
};
}
extern "C" void si_qa_start(){
    const auto folder=qEnvironmentVariable("SI_QA_DIR");
    if(folder.isEmpty())return;
    for(auto *w:QGuiApplication::topLevelWindows()){
        if(auto *quick=qobject_cast<QQuickWindow*>(w)){
            if(quick->isVisible()){new Runner(quick,folder);return;}
        }
    }
}
