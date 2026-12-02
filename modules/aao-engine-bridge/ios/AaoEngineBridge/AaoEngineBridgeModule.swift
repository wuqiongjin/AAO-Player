import AaoEngine
import ExpoModulesCore

public class AaoEngineBridgeModule: Module {
  public func definition() -> ModuleDefinition {
    Name("AaoEngineBridge")

    Function("getEngineVersion") { () -> String in
      guard let cStr = aao_engine_version() else {
        return "aao-engine unknown"
      }
      return String(cString: cStr)
    }
  }
}
