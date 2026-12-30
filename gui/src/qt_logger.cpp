#include <QtCore/qlogging.h>
#include <QtCore/QString>
#include <QtCore/QByteArray>
#include <cstddef>
extern "C" void si_log_bytes(const char *, std::size_t);
static void handler(QtMsgType type, const QMessageLogContext &ctx, const QString &msg) {
    const QByteArray bytes = qFormatLogMessage(type, ctx, msg).toUtf8();
    si_log_bytes(bytes.constData(), static_cast<std::size_t>(bytes.size()));
}
extern "C" void si_install_qt_logger() {
    qSetMessagePattern(QStringLiteral("[%{time yyyy-MM-dd hh:mm:ss.zzz}] [%{type}] [%{category}] %{message}"));
    qInstallMessageHandler(handler);
}

#include <QtGui/QGuiApplication>
#include <QtGui/QPixmap>
#include <QtGui/QIcon>
#include <QtGui/QWindow>

extern "C" void si_icon(const unsigned char *data, std::size_t size) {
    QPixmap image;
    if (image.loadFromData(data, static_cast<uint>(size), "PNG"))
        QGuiApplication::setWindowIcon(QIcon(image));
    QGuiApplication::setApplicationName(QStringLiteral("SystemIndexer"));
    QGuiApplication::setOrganizationName(QStringLiteral("SystemIndexer"));
}
extern "C" bool si_ready() {
    for (QWindow *w : QGuiApplication::topLevelWindows())
        if (w->isVisible()) return true;
    return false;
}
