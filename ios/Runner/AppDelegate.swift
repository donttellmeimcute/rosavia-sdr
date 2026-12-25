import AVFoundation
import CoreLocation
import JavaScriptCore
import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let orbit = OrbitBridge()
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
    orbit.register(engineBridge.applicationRegistrar.messenger())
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

private final class OrbitBridge: NSObject, CLLocationManagerDelegate {
  private let worker = DispatchQueue(label: "rosavia.orbit", qos: .userInitiated)
  private var engine: JSContext?
  private var location: CLLocationManager?
  private var channel: FlutterMethodChannel?
  private var watching = false

  func register(_ messenger: FlutterBinaryMessenger) {
    let bridge = FlutterMethodChannel(name: "rosavia/orbit", binaryMessenger: messenger)
    channel = bridge
    bridge.setMethodCallHandler { [weak self] call, result in
      guard let self = self else { result(nil); return }
      switch call.method {
      case "watch":
        self.watching = call.arguments as? Bool == true
        if self.watching {
          if self.location == nil {
            let manager = CLLocationManager()
            manager.desiredAccuracy = kCLLocationAccuracyHundredMeters
            manager.distanceFilter = 250
            self.location = manager
            manager.delegate = self
          }
          self.updateLocation(CLLocationManager.authorizationStatus())
        } else {
          self.location?.stopUpdatingLocation()
        }
        result(nil)
      case "solve":
        guard let args = call.arguments as? [Any], args.count == 6 else { result(nil); return }
        self.worker.async {
          if self.engine == nil, let js = JSContext() {
            for name in ["sgp4", "orbit"] {
              let key = FlutterDartProject.lookupKey(forAsset: "assets/orbit/" + name + ".txt")
              guard let path = Bundle.main.path(forResource: key, ofType: nil),
                    let script = try? String(contentsOfFile: path, encoding: .utf8) else { break }
              js.evaluateScript(script)
            }
            self.engine = js
          }
          self.engine?.exception = nil
          let value = self.engine?.objectForKeyedSubscript("solve")?.call(withArguments: args)
          let output = value?.isString == true ? value?.toString() : nil
          DispatchQueue.main.async { result(output) }
        }
      default: result(FlutterMethodNotImplemented)
      }
    }
  }

  private func updateLocation(_ status: CLAuthorizationStatus) {
    guard watching else { return }
    switch status {
    case .notDetermined: location?.requestWhenInUseAuthorization()
    case .authorizedAlways, .authorizedWhenInUse: location?.startUpdatingLocation()
    default: channel?.invokeMethod("denied", arguments: nil)
    }
  }

  func locationManager(_ manager: CLLocationManager, didChangeAuthorization status: CLAuthorizationStatus) {
    updateLocation(status)
  }

  func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
    guard watching, let fix = locations.last, fix.horizontalAccuracy >= 0,
          abs(fix.timestamp.timeIntervalSinceNow) < 120 else { return }
    channel?.invokeMethod("site", arguments: [
      fix.coordinate.latitude, fix.coordinate.longitude, fix.verticalAccuracy < 0 ? 0 : fix.altitude
    ])
  }

  func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
    if watching { channel?.invokeMethod("unavailable", arguments: nil) }
  }
}
