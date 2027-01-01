// The desktop uses QGuiApplication. A native Windows notification icon
// avoids a QtWidgets dependency and is restored when Explorer restarts.
#include <QtCore/QDir>
#include <QtCore/QSettings>
#include <QtCore/QVariant>
#include <QtCore/QPointer>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>
#ifdef Q_OS_WIN
#include <windows.h>
#include <shellapi.h>
namespace {
constexpr UINT callback = WM_APP + 113;
HWND receiver = nullptr;
QPointer<QWindow> mainWindow;
UINT taskbar = 0;
bool active = false;
bool watching = true;

void send(const QString &action) {
    if (mainWindow) QMetaObject::invokeMethod(mainWindow,"trayAction", Qt::QueuedConnection,
                                              Q_ARG(QVariant, QVariant(action)));
}
bool icon(DWORD command) {
    NOTIFYICONDATAW data = {};
    data.cbSize = sizeof(data);
    data.hWnd = receiver;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = callback;
    data.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1));
    if (!data.hIcon) data.hIcon = LoadIconW(nullptr, MAKEINTRESOURCEW(32512));
    const QString tip = watching ? QStringLiteral("SystemIndexer · Отслеживание включено")
                                 : QStringLiteral("SystemIndexer · Отслеживание приостановлено");
    tip.toWCharArray(data.szTip);
    return Shell_NotifyIconW(command,&data) != FALSE;
}
LRESULT CALLBACK handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (taskbar && msg == taskbar && active) {
        if (!icon(NIM_ADD)) {
            active=false;
            QGuiApplication::setQuitOnLastWindowClosed(true);
            send(QStringLiteral("unavailable"));
        }
        return 0;
    }
    if (msg != callback) return DefWindowProcW(h,msg,w,l);
    if (l == WM_LBUTTONUP || l == NIN_KEYSELECT) {
        send(QStringLiteral("open"));
    } else if (l == WM_RBUTTONUP || l == WM_CONTEXTMENU) {
        POINT pt{};
        GetCursorPos(&pt);
        HMENU menu=CreatePopupMenu();
        if (!menu) return 0;
        AppendMenuW(menu,MF_STRING,1,L"Открыть SystemIndexer");
        AppendMenuW(menu,MF_STRING,2,watching ? L"Приостановить отслеживание" : L"Возобновить отслеживание");
        AppendMenuW(menu,MF_SEPARATOR,0,nullptr);
        AppendMenuW(menu,MF_STRING,3,L"Выйти");
        SetMenuDefaultItem(menu,1,FALSE);
        SetForegroundWindow(h);
        const UINT choice=TrackPopupMenu(menu,TPM_RETURNCMD | TPM_RIGHTBUTTON,pt.x,pt.y,0,h,nullptr);
        DestroyMenu(menu);
        PostMessageW(h,WM_NULL,0,0);
        if(choice==1) send(QStringLiteral("open"));
        if(choice==2) send(QStringLiteral("toggle"));
        if(choice==3) send(QStringLiteral("exit"));
    }
    return 0;
}
void removeTray() {
    if (active) icon(NIM_DELETE);
    active=false;
    if (receiver) DestroyWindow(receiver);
    receiver=nullptr;
    QGuiApplication::setQuitOnLastWindowClosed(true);
}
bool setup() {
    for (auto *window : QGuiApplication::topLevelWindows()) {
        if (window->objectName()==QStringLiteral("system-indexer-main")) mainWindow=window;
    }
    if (!mainWindow) return false;
    if (!receiver) {
        auto app = GetModuleHandleW(nullptr);
        WNDCLASSW cls = {};
        cls.lpfnWndProc=handler;
        cls.hInstance=app;
        cls.lpszClassName=L"SystemIndexerTrayReceiver";
        if(!RegisterClassW(&cls) && GetLastError()!=ERROR_CLASS_ALREADY_EXISTS) return false;
        // A hidden top-level window receives the TaskbarCreated broadcast.
        receiver = CreateWindowExW(WS_EX_TOOLWINDOW,cls.lpszClassName,L"",WS_POPUP,0,0,0,0,
                                   nullptr,nullptr,app,nullptr);
        if(!receiver) return false;
        taskbar = RegisterWindowMessageW(L"TaskbarCreated");
        static bool connected=false;
        if (!connected) {
            QObject::connect(qApp,&QCoreApplication::aboutToQuit,qApp,[]{removeTray();});
            connected=true;
        }
    }
    if (!icon(active ? NIM_MODIFY : NIM_ADD)) {
        removeTray();
        return false;
    }
    active=true;
    QGuiApplication::setQuitOnLastWindowClosed(false);
    return true;
}

// 0 is an inspection, 1 an opt-in, 2 an opt-out. Never change another
// installation's command. QA builds use only the private test settings file.
int startup(int action) {
#ifdef SI_QA
    const auto dir = qEnvironmentVariable("SI_QA_DIR");
    if (dir.isEmpty()) return -1;
    QSettings run(QDir(dir).filePath("startup.ini"), QSettings::IniFormat);
#else
    QSettings run(QStringLiteral("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"), QSettings::NativeFormat);
#endif
    const QString name=QStringLiteral("SystemIndexer");
    const QString command=QStringLiteral("\"") + QDir::toNativeSeparators(QCoreApplication::applicationFilePath())
                          + QStringLiteral("\" --background");
    const QString current=run.value(name).toString();
    if (run.contains(name) && current != command) return -2;
    if (action == 1) {
        if (command.size()>260) return -3;
        run.setValue(name,command);
    } else if (action == 2) {
        run.remove(name);
    }
    if (action) run.sync();
    if (run.status()!=QSettings::NoError && (action || run.contains(name))) return -1;
    return run.value(name).toString()==command ? 1 : 0;
}
}
#endif

extern "C" int si_background(int action, bool enabled) {
#ifdef Q_OS_WIN
    if (action>=0 && action<=2) return startup(action);
    watching = enabled;
#ifdef SI_QA
    if (!qEnvironmentVariableIsEmpty("SI_QA_DIR")) {
        QGuiApplication::setQuitOnLastWindowClosed(action!=3);
        return action==3 ? 1 : 0;
    }
#endif
    if (action==3) return setup() ? 1 : -1;
    if (action==4) { removeTray(); return 0; }
#endif
    return -1;
}
