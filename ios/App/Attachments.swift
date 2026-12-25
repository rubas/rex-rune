import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// What goes along with a reply or a new task. The host saves it and names the files to the agent.
nonisolated struct Files: Encodable, Equatable, Sendable {
    var audio: Data?
    var photos: [Data] = []
}

struct Attachments: Equatable {
    static let most = 4

    struct Photo: Identifiable, Equatable {
        let id = UUID()
        let data: Data
        let image: UIImage
    }

    struct Voice: Equatable {
        let audio: Data
        let length: TimeInterval
    }

    var photos: [Photo] = []
    /// Stays here until it has arrived, so that nothing he said is lost.
    var voice: Voice?

    /// How many photos are still on their way from the library. Nothing goes out without them.
    var loading = 0

    var isEmpty: Bool { photos.isEmpty && voice == nil && loading == 0 }
    var files: Files? {
        photos.isEmpty && voice == nil ? nil : Files(audio: voice?.audio, photos: photos.map(\.data))
    }

    static func photo(from data: Data) async -> Photo? {
        guard let small = await shrink(data), let image = UIImage(data: small) else { return nil }
        return Photo(data: small, image: image)
    }

    /// Large enough to read a screenshot, and four of them fit into one message.
    @concurrent nonisolated static func shrink(_ data: Data) async -> Data? {
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                       kCGImageSourceThumbnailMaxPixelSize: 2048] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return nil }
        let result = NSMutableData()
        guard let output = CGImageDestinationCreateWithData(result, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(output, image, [kCGImageDestinationLossyCompressionQuality: 0.75] as CFDictionary)
        return CGImageDestinationFinalize(output) ? result as Data : nil
    }
}

/// Takes photos from the library or the camera.
struct AttachButton: View {
    @Binding var attached: Attachments
    @State private var choosing = false
    @State private var shooting = false
    @State private var chosen: [PhotosPickerItem] = []

    var body: some View {
        Menu("Add photo", systemImage: "plus") {
            Button("Photo Library", systemImage: "photo.on.rectangle") { choosing = true }
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                Button("Take Photo", systemImage: "camera") { shooting = true }
            }
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 20, weight: .medium))
        .foregroundStyle(Color.strong)
        .frame(width: 40, height: 44)
        .contentShape(Rectangle())
        .disabled(attached.photos.count >= Attachments.most)
        .photosPicker(isPresented: $choosing, selection: $chosen,
                      maxSelectionCount: max(1, Attachments.most - attached.photos.count), matching: .images)
        .fullScreenCover(isPresented: $shooting) {
            Camera { data in
                attached.loading += 1
                Task { await add(data) }
            }.ignoresSafeArea()
        }
        .onChange(of: chosen) { _, items in
            guard !items.isEmpty else { return }
            chosen = []
            attached.loading += items.count
            Task {
                for item in items { await add(try? await item.loadTransferable(type: Data.self)) }
            }
        }
    }
}

extension AttachButton {
    private func add(_ data: Data?) async {
        let photo = if let data { await Attachments.photo(from: data) } else { Attachments.Photo?.none }
        // The draft can be gone meanwhile, with what it had.
        guard attached.loading > 0 else { return }
        attached.loading -= 1
        if let photo, attached.photos.count < Attachments.most { attached.photos.append(photo) }
    }
}

/// The photos and the voice note that go out next, each with a way to drop it.
struct AttachmentStrip: View {
    @Binding var attached: Attachments

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(attached.photos) { photo in
                    removable("Remove photo") { attached.photos.removeAll { $0.id == photo.id } } content: {
                        Image(uiImage: photo.image).resizable().scaledToFill()
                            .frame(width: 56, height: 56)
                            .clipShape(.rect(cornerRadius: 10))
                    }
                }
                if attached.loading > 0 { ProgressView().frame(width: 56, height: 56) }
                if let voice = attached.voice {
                    removable("Remove voice note") { attached.voice = nil } content: {
                        Label(Duration.seconds(voice.length).formatted(.time(pattern: .minuteSecond)), systemImage: "waveform")
                            .font(.footnote.weight(.semibold)).monospacedDigit()
                            .foregroundStyle(Color.strong)
                            .padding(.leading, 12).padding(.trailing, 34)
                            .frame(height: 56)
                            .background(Color.raised, in: .rect(cornerRadius: 10))
                    }
                }
            }
            .padding(.horizontal, 12)
        }
        .scrollIndicators(.hidden)
        .frame(height: 62)
    }

    private func removable(_ label: LocalizedStringKey, _ remove: @escaping () -> Void,
                           @ViewBuilder content: () -> some View) -> some View {
        content().overlay(alignment: .topTrailing) {
            Button(label, systemImage: "xmark", action: remove)
                .labelStyle(.iconOnly)
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(.white)
                .frame(width: 22, height: 22)
                .background(.black.opacity(0.65), in: .circle)
                .frame(width: 34, height: 34)
                .contentShape(Rectangle())
                .offset(x: 4, y: -4)
        }
    }
}

private struct Camera: UIViewControllerRepresentable {
    let took: (Data) -> Void
    @Environment(\.dismiss) private var dismiss

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(self) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let camera: Camera
        init(_ camera: Camera) { self.camera = camera }

        func imagePickerController(_: UIImagePickerController,
                                   didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            if let image = info[.originalImage] as? UIImage, let data = image.jpegData(compressionQuality: 0.9) {
                camera.took(data)
            }
            camera.dismiss()
        }

        func imagePickerControllerDidCancel(_: UIImagePickerController) { camera.dismiss() }
    }
}
