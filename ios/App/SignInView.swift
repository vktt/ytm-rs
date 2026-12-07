import SwiftUI
import WebKit

struct SignInView: View {
    @Environment(AppState.self) private var state
    @Environment(\.dismiss) private var dismiss
    @State private var error: String?
    @State private var showChannels = false
    var body: some View {
        NavigationStack {
            SignInWebView(service: state.service) { result in
                switch result {
                case .success:
                    Task { await state.signedInSuccessfully(); if state.channels.count > 1 { showChannels = true } else { dismiss() } }
                case .failure(let failure): error = failure.localizedDescription
                }
            }
            .navigationTitle("Sign In")
            .navigationBarTitleDisplayMode(.inline)
            .sheet(isPresented: $showChannels, onDismiss: { dismiss() }) { ChannelPicker() }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            .alert("Sign In Failed", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
                Button("OK", role: .cancel) { error = nil }
            } message: { Text(error ?? "") }
        }
    }
}

struct ChannelPicker: View {
    @Environment(AppState.self) private var state
    @Environment(\.dismiss) private var dismiss
    @State private var switching = false
    var body: some View {
        NavigationStack {
            List(state.channels.indices, id: \.self) { index in
                let channel = state.channels[index]
                Button {
                    if channel.isSelected { dismiss(); return }
                    switching = true
                    Task { await state.switchChannel(channel); switching = false; if state.errorMessage == nil { dismiss() } }
                } label: {
                    HStack {
                        ArtworkImage(url: channel.avatarUrl, size: 40, round: true)
                        VStack(alignment: .leading) {
                            Text(channel.name)
                            if let handle = channel.handle { Text(handle).font(.caption).foregroundStyle(.secondary) }
                        }
                        Spacer()
                        if channel.isSelected { Image(systemName: "checkmark") }
                    }
                }.disabled(switching)
            }
            .navigationTitle("Switch account / channel")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            .alert("Account Error", isPresented: Binding(get: { state.errorMessage != nil }, set: { if !$0 { state.errorMessage = nil } })) {
                Button("OK", role: .cancel) { state.errorMessage = nil }
            } message: { Text(state.errorMessage ?? "") }
        }
    }
}

private struct SignInWebView: UIViewRepresentable {
    let service: YtmService
    let completion: (Result<Void, Error>) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(service: service, completion: completion) }
    func makeUIView(context: Context) -> WKWebView {
        let webView = WKWebView(frame: .zero, configuration: WKWebViewConfiguration())
        webView.customUserAgent = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"
        webView.navigationDelegate = context.coordinator
        webView.load(URLRequest(url: URL(string: "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F")!))
        return webView
    }
    func updateUIView(_ webView: WKWebView, context: Context) {}

    @MainActor final class Coordinator: NSObject, WKNavigationDelegate {
        let service: YtmService
        let completion: (Result<Void, Error>) -> Void
        var processing = false
        init(service: YtmService, completion: @escaping (Result<Void, Error>) -> Void) {
            self.service = service; self.completion = completion
        }
        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            guard webView.url?.scheme == "https", webView.url?.host?.lowercased() == "music.youtube.com", !processing else { return }
            processing = true
            Task {
                let cookies = await webView.configuration.websiteDataStore.httpCookieStore.allCookies()
                let youtubeCookies = cookies.filter {
                    let domain = $0.domain.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
                    return (domain == "youtube.com" || domain.hasSuffix(".youtube.com")) && ($0.expiresDate == nil || $0.expiresDate! > Date())
                }
                guard youtubeCookies.contains(where: { $0.name == "SAPISID" || $0.name == "__Secure-3PAPISID" }) else { processing = false; return }
                let header = youtubeCookies.map { "\($0.name)=\($0.value)" }.joined(separator: "; ")
                do { try await service.setSessionCookies(header); completion(.success(())) }
                catch { processing = false; completion(.failure(error)) }
            }
        }
    }
}
