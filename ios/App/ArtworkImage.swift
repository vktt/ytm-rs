import SwiftUI

struct ArtworkImage: View {
    let url: String?
    var size: CGFloat = 120
    var round = false

    var body: some View {
        Group {
            if let url, let fileURL = URL(string: url), fileURL.isFileURL, let image = UIImage(contentsOfFile: fileURL.path) {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                AsyncImage(url: url.flatMap(URL.init(string:))) { phase in
                    if let image = phase.image { image.resizable().scaledToFill() }
                    else { Rectangle().fill(.quaternary).overlay { Image(systemName: "music.note").foregroundStyle(.secondary) } }
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: round ? size / 2 : 8))
    }
}

extension FfiTrack {
    var artistText: String { artists.map(\.name).joined(separator: ", ") }
    var artworkURL: String? { thumbs.last?.url }
}
