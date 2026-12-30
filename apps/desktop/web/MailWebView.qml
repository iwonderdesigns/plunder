import QtQuick
import QtWebEngine

WebEngineView {
    id: view
    objectName: "mailWebView"
    required property url documentUrl
    property url loadedDocument
    readonly property bool ready: !!loadedDocument.toString() && loadedDocument === documentUrl
    signal failed()
    url: documentUrl
    settings.javascriptEnabled: false
    settings.javascriptCanOpenWindows: false
    settings.pluginsEnabled: false
    settings.localStorageEnabled: false
    settings.localContentCanAccessFileUrls: false
    settings.localContentCanAccessRemoteUrls: false
    // Only private-scheme raster resources pass the request interceptor and CSP.
    settings.autoLoadImages: true
    settings.errorPageEnabled: false
    settings.fullScreenSupportEnabled: false
    settings.navigateOnDropEnabled: false
    settings.dnsPrefetchEnabled: false
    settings.webGLEnabled: false
    settings.focusOnNavigationEnabled: false
    onContextMenuRequested: request => request.accepted = true
    onNavigationRequested: request => {
        if (request.url.toString() !== documentUrl.toString())
            request.reject()
    }
    onLoadingChanged: info => {
        // A superseded load can finish after the next message was selected.
        if (info.url.toString() !== documentUrl.toString()) return
        if (info.status === WebEngineView.LoadSucceededStatus) {
            history.clear()
            loadedDocument = info.url
        } else if (info.status === WebEngineView.LoadFailedStatus) {
            failed()
        }
    }
    onRenderProcessTerminated: failed()
}
