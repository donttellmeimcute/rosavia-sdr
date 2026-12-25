import AVFoundation
import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    // Rosa SDR guardaba la dirección en AppStorage. Conserva cualquier cambio hecho en Rosavia.
    let defaults = UserDefaults.standard
    if defaults.object(forKey: "flutter.ip") == nil,
       let oldIP = defaults.string(forKey: "plutoIP")?.trimmingCharacters(in: .whitespacesAndNewlines) {
      let parts = oldIP.split(separator: ".", omittingEmptySubsequences: false)
      if parts.count == 4 && parts.allSatisfy({ UInt8($0) != nil }) {
        defaults.set(oldIP, forKey: "flutter.ip")
      }
    }
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let files = FlutterMethodChannel(name: "rosavia/sstv", binaryMessenger: engineBridge.applicationRegistrar.messenger())
    files.setMethodCallHandler { call, result in
      guard call.method == "exportPNG" else { result(FlutterMethodNotImplemented); return }
      guard let png = call.arguments as? FlutterStandardTypedData,
            let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene })
              .first(where: { $0.activationState == .foregroundActive }),
            let presenter = scene.windows.first(where: { $0.isKeyWindow })?.rootViewController,
            presenter.presentedViewController == nil else {
        result(FlutterError(code: "unavailable", message: "No se puede abrir Compartir.", details: nil))
        return
      }
      let file = FileManager.default.temporaryDirectory.appendingPathComponent("SSTV-\(UUID().uuidString).png")
      do {
        try png.data.write(to: file, options: .atomic)
      } catch {
        result(FlutterError(code: "write", message: error.localizedDescription, details: nil))
        return
      }
      let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
      if let popover = sheet.popoverPresentationController {
        popover.sourceView = presenter.view
        let bounds = presenter.view.bounds
        popover.sourceRect = CGRect(x: bounds.midX, y: bounds.midY, width: 1, height: 1)
        popover.permittedArrowDirections = []
      }
      sheet.completionWithItemsHandler = { _, _, _, error in
        try? FileManager.default.removeItem(at: file)
        if let error = error {
          result(FlutterError(code: "share", message: error.localizedDescription, details: nil))
        } else {
          result(nil)
        }
      }
      presenter.present(sheet, animated: true)
    }
    let audio = FlutterMethodChannel(
      name: "rosavia/audio", binaryMessenger: engineBridge.applicationRegistrar.messenger())
    audio.setMethodCallHandler { call, result in
      guard call.method == "playback" else { result(FlutterMethodNotImplemented); return }
      // CPAL consulta los canales y la frecuencia de la ruta al abrir el receptor.
      let session = AVAudioSession.sharedInstance()
      do {
        try session.setCategory(.playback, mode: .default, options: [.mixWithOthers])
        try session.setActive(true)
        result(nil)
      } catch {
        result(FlutterError(code: "playback", message: error.localizedDescription, details: nil))
      }
    }
    let channel = FlutterMethodChannel(name: "rosavia/mic", binaryMessenger: engineBridge.applicationRegistrar.messenger())
    channel.setMethodCallHandler { call, result in
      guard call.method == "allow" else { result(FlutterMethodNotImplemented); return }
      let session = AVAudioSession.sharedInstance()
      session.requestRecordPermission { granted in
        DispatchQueue.main.async {
          guard granted else { result(false); return }
          do {
            try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
            try session.setActive(true)
            result(true)
          } catch { result(false) }
        }
      }
    }
  }
}
