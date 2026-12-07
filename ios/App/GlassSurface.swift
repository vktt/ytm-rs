import SwiftUI

private struct GlassSurface<Surface: Shape>: ViewModifier {
    let shape: Surface

    @ViewBuilder func body(content: Content) -> some View {
        if #available(iOS 26.0, *) {
            content.glassEffect(.regular.interactive(), in: shape)
        } else {
            content.background(.ultraThinMaterial, in: shape)
        }
    }
}

extension View {
    func glassSurface<Surface: Shape>(in shape: Surface) -> some View {
        modifier(GlassSurface(shape: shape))
    }
}
