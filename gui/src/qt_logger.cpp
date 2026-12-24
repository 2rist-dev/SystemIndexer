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
