internal import NitroLayout

internal final class SelectableTextMeasureContext {
  typealias MeasureFunction = (Float, NLConstraintMode, Float, NLConstraintMode) -> NLSize

  let measure: MeasureFunction

  init(measure: @escaping MeasureFunction) {
    self.measure = measure
  }
}
