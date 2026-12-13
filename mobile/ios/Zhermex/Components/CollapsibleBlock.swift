import SwiftUI
import ZhermexCore

/// Disclosure card for thinking traces and tool calls.
/// Always collapsed by default per Zhermex UX guidelines.
struct CollapsibleBlock<Leading: View, Content: View>: View {
  let title: String
  var subtitle: String? = nil
  var statusColor: Color? = nil
  var isExpanded: Binding<Bool>
  @ViewBuilder let leading: () -> Leading
  @ViewBuilder let content: () -> Content

  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    VStack(alignment: .leading, spacing: 0) {
      Button {
        withAnimation(.snappy(duration: 0.2)) {
          isExpanded.wrappedValue.toggle()
        }
      } label: {
        HStack(spacing: 8) {
          leading()
          VStack(alignment: .leading, spacing: 2) {
            Text(title)
              .font(.footnote.weight(.medium))
              .foregroundStyle(palette.text)
              .lineLimit(1)
            if let subtitle, !subtitle.isEmpty {
              Text(subtitle)
                .font(.caption2)
                .foregroundStyle(statusColor ?? palette.textMuted)
                .lineLimit(1)
            }
          }
          Spacer(minLength: 4)
          Image(systemName: isExpanded.wrappedValue ? "chevron.up" : "chevron.down")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(palette.textMuted)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .contentShape(Rectangle())
      }
      .buttonStyle(.plain)

      if isExpanded.wrappedValue {
        Divider()
          .overlay(palette.border)
        content()
          .padding(.horizontal, 12)
          .padding(.vertical, 10)
      }
    }
    .background(palette.toolSurface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 12, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
  }
}

/// Convenience self-managed collapsed-by-default wrapper.
struct LocalCollapsibleBlock<Leading: View, Content: View>: View {
  let title: String
  var subtitle: String? = nil
  var statusColor: Color? = nil
  @State private var expanded: Bool = false
  @ViewBuilder let leading: () -> Leading
  @ViewBuilder let content: () -> Content

  var body: some View {
    CollapsibleBlock(
      title: title,
      subtitle: subtitle,
      statusColor: statusColor,
      isExpanded: $expanded,
      leading: leading,
      content: content
    )
  }
}
