// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Foundation
import ImageIO
import VitruvianAtriumCore
import VitruvianAtriumServices
import VitruvianToolProtocol

/// How large the preview draws its picture: fitted to the window, or at a
/// scale the person picked. Plain values, so the tests check the arithmetic
/// without drawing.
package enum ImagePreviewZoom: Equatable, Sendable {
    /// As large as fits the window, and never past the picture's own size.
    case fit
    /// This many points for every pixel of the picture.
    case scale(Double)

    /// The least and the most a picture is scaled.
    package static let range: ClosedRange<Double> = 0.05...8
    /// One press of the zoom buttons.
    package static let step = 1.25

    /// The scale that fits a picture of `image` pixels in `viewport`
    /// points: smaller when it is larger, its own size when it fits.
    package static func fitScale(image: CGSize, viewport: CGSize) -> Double {
        guard image.width > 0, image.height > 0, viewport.width > 0, viewport.height > 0 else { return 1 }
        return min(1, Double(viewport.width / image.width), Double(viewport.height / image.height))
    }

    /// The scale the picture is drawn at.
    package func scale(image: CGSize, viewport: CGSize) -> Double {
        switch self {
        case .fit: return Self.fitScale(image: image, viewport: viewport)
        case .scale(let scale): return Self.clamped(scale)
        }
    }

    package func zoomedIn(image: CGSize, viewport: CGSize) -> ImagePreviewZoom {
        .scale(Self.clamped(scale(image: image, viewport: viewport) * Self.step))
    }

    package func zoomedOut(image: CGSize, viewport: CGSize) -> ImagePreviewZoom {
        .scale(Self.clamped(scale(image: image, viewport: viewport) / Self.step))
    }

    /// What a double click, or the middle button, does: from fitted to the
    /// picture's own size, and from any scale back to fitted.
    package var toggled: ImagePreviewZoom {
        self == .fit ? .scale(1) : .fit
    }

    /// The middle button's words: what pressing it goes to.
    package func toggleLabel(_ words: ImagePreviewStrings) -> String {
        self == .fit ? "100%" : words.fit
    }

    /// The scale as a percentage, as the header shows it.
    package static func percent(_ scale: Double) -> String {
        "\(Int((scale * 100).rounded()))%"
    }

    private static func clamped(_ scale: Double) -> Double {
        min(max(scale, range.lowerBound), range.upperBound)
    }
}

/// What the preview knows of a picture's bytes: its kind, its size in
/// pixels, and a name it may be saved under. Nothing here draws.
package enum ImagePreviewFile {
    /// The kinds a tool's picture may be, by the extension a file of each
    /// takes; `ToolPanelImage.dataPrefixes` lists the same four.
    package static let extensions: Set<String> = ["png", "jpg", "jpeg", "gif", "webp"]
    /// The longest name a saved picture is given, extension and all.
    package static let longestName = 120

    /// The kind of picture `data` is, by its first bytes, as an extension;
    /// nil for none of the four.
    package static func kind(of data: Data) -> String? {
        let bytes = [UInt8](data.prefix(12))
        if bytes.starts(with: [0x89, 0x50, 0x4E, 0x47]) { return "png" }
        if bytes.starts(with: [0xFF, 0xD8, 0xFF]) { return "jpg" }
        if bytes.starts(with: Array("GIF8".utf8)) { return "gif" }
        if bytes.count >= 12, bytes.starts(with: Array("RIFF".utf8)), Array(bytes[8..<12]) == Array("WEBP".utf8) {
            return "webp"
        }
        return nil
    }

    /// The extension the picture is saved with: its bytes' kind, else its
    /// file's own when that is a picture's, else PNG.
    package static func fileExtension(of image: ToolPanelImage?, data: Data?) -> String {
        if let data, let kind = kind(of: data) { return kind }
        if case .file(let url)? = image {
            let own = url.pathExtension.lowercased()
            if extensions.contains(own) { return own }
        }
        return "png"
    }

    /// A name `title` may be saved under, ending in `ext`: only its last
    /// part, past any slash or colon, so it never names a folder; no
    /// control characters, none of the characters a file name may not
    /// have, no leading dot, so it is never hidden; never empty, and never
    /// longer than `longestName`. A title that already ends in one of the
    /// picture extensions keeps it.
    package static func sanitizedName(_ title: String?, extension ext: String) -> String {
        let forbidden = CharacterSet(charactersIn: "/\\:*?\"<>|").union(.controlCharacters).union(.newlines)
        let last = (title ?? "").components(separatedBy: CharacterSet(charactersIn: "/\\:")).last ?? ""
        var name = String(String.UnicodeScalarView(last.unicodeScalars.filter { !forbidden.contains($0) }))
        name = name.trimmingCharacters(in: .whitespaces)
        while name.hasPrefix(".") { name = String(name.dropFirst()).trimmingCharacters(in: .whitespaces) }
        let own = (name as NSString).pathExtension.lowercased()
        var stem = extensions.contains(own) ? (name as NSString).deletingPathExtension : name
        var suffix = extensions.contains(own) ? own : ext.lowercased()
        if !extensions.contains(suffix) { suffix = "png" }
        stem = stem.trimmingCharacters(in: .whitespaces)
        if stem.isEmpty || stem.allSatisfy({ $0 == "." }) { stem = "image" }
        let room = longestName - suffix.count - 1
        if stem.count > room { stem = String(stem.prefix(room)).trimmingCharacters(in: .whitespaces) }
        return stem + "." + suffix
    }

    /// The picture's size in pixels, read from its bytes without drawing
    /// it; nil for bytes that are no picture.
    package static func pixelSize(of data: Data) -> CGSize? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int,
              let height = properties[kCGImagePropertyPixelHeight] as? Int, width > 0, height > 0 else { return nil }
        return CGSize(width: width, height: height)
    }

    /// The header's size line: "1280 × 720 px".
    package static func dimensions(_ pixels: CGSize) -> String {
        "\(Int(pixels.width)) × \(Int(pixels.height)) px"
    }

    /// The picture's bytes: its own, or its file's. Read when the preview
    /// shows a new picture, never while drawing.
    package static func bytes(of image: ToolPanelImage?) -> Data? {
        switch image {
        case .bytes(let data)?: return data
        case .file(let url)?: return try? Data(contentsOf: url, options: .mappedIfSafe)
        case nil: return nil
        }
    }
}

/// The line above the preview's picture: the tool's title when it sent
/// one, else what the page said the picture shows, else a plain word.
package enum ImagePreviewTitle {
    package static func line(_ preview: ToolPanelHost.ImagePreview, language: String, words: ImagePreviewStrings) -> String {
        let said = preview.title.map { ToolOwnWords.oneLine($0.text(for: language)) } ?? preview.alt
        guard let said, !said.trimmingCharacters(in: .whitespaces).isEmpty else { return words.untitled }
        return said
    }
}

/// The copies of pictures the preview writes for Preview to open: each in
/// a folder of its own under the temporary folder's `vitruvian-preview`,
/// readable by the person alone, and every one of them deleted when the
/// preview closes or the app quits. It deletes only what it wrote.
@MainActor
package final class ImagePreviewTempFiles {
    package let root: URL
    private(set) package var written: [URL] = []

    package init(root: URL = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
                    .appendingPathComponent("vitruvian-preview", isDirectory: true)) {
        self.root = root
    }

    /// Writes `data` as `name` (already sanitized) and returns where.
    package func write(_ data: Data, named name: String) throws -> URL {
        let files = FileManager.default
        try files.createDirectory(at: root, withIntermediateDirectories: true,
                                  attributes: [.posixPermissions: 0o700])
        let folder = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try files.createDirectory(at: folder, withIntermediateDirectories: false,
                                  attributes: [.posixPermissions: 0o700])
        let file = folder.appendingPathComponent(ImagePreviewFile.sanitizedName(name, extension: "png"))
        written.append(folder)
        try data.write(to: file, options: .withoutOverwriting)
        try files.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        return file
    }

    /// Deletes every folder it wrote, and nothing else.
    package func removeAll() {
        for folder in written where folder.deletingLastPathComponent().standardizedFileURL == root.standardizedFileURL {
            try? FileManager.default.removeItem(at: folder)
        }
        written.removeAll()
    }
}

/// The preview's own words, in every language the app speaks. A tool's
/// title and caption are never here: they are shown as the tool wrote them.
package struct ImagePreviewStrings: Equatable, Sendable {
    package let close: String
    package let copy: String
    /// The brief badge after a copy.
    package let copied: String
    package let save: String
    package let openInPreview: String
    /// The middle zoom button when it goes back to fitting the window.
    package let fit: String
    package let zoomIn: String
    package let zoomOut: String
    /// Beside the title while the tool's full-size picture is on its way.
    package let loading: String
    /// The title of a picture nobody named.
    package let untitled: String

    package static func of(_ language: AppLanguage) -> ImagePreviewStrings {
        switch language {
        case .enUS:
            return .init(close: "Close", copy: "Copy", copied: "Copied", save: "Save…", openInPreview: "Open in Preview",
                         fit: "Fit", zoomIn: "Zoom In", zoomOut: "Zoom Out", loading: "Loading full size",
                         untitled: "Image")
        case .ptBR:
            return .init(close: "Fechar", copy: "Copiar", copied: "Copiado", save: "Salvar…",
                         openInPreview: "Abrir no Pré-Visualização", fit: "Ajustar", zoomIn: "Ampliar",
                         zoomOut: "Reduzir", loading: "Carregando tamanho real", untitled: "Imagem")
        case .tr:
            return .init(close: "Kapat", copy: "Kopyala", copied: "Kopyalandı", save: "Kaydet…",
                         openInPreview: "Önizleme’de Aç", fit: "Sığdır", zoomIn: "Yakınlaştır", zoomOut: "Uzaklaştır",
                         loading: "Tam boyut yükleniyor", untitled: "Görüntü")
        case .ru:
            return .init(close: "Закрыть", copy: "Скопировать", copied: "Скопировано", save: "Сохранить…",
                         openInPreview: "Открыть в Просмотре", fit: "Вписать", zoomIn: "Увеличить",
                         zoomOut: "Уменьшить", loading: "Загрузка полного размера", untitled: "Изображение")
        case .es:
            return .init(close: "Cerrar", copy: "Copiar", copied: "Copiado", save: "Guardar…",
                         openInPreview: "Abrir en Vista Previa", fit: "Ajustar", zoomIn: "Ampliar", zoomOut: "Reducir",
                         loading: "Cargando tamaño completo", untitled: "Imagen")
        case .sk:
            return .init(close: "Zavrieť", copy: "Kopírovať", copied: "Skopírované", save: "Uložiť…",
                         openInPreview: "Otvoriť v aplikácii Náhľad", fit: "Prispôsobiť", zoomIn: "Zväčšiť",
                         zoomOut: "Zmenšiť", loading: "Načítava sa plná veľkosť", untitled: "Obrázok")
        case .de:
            return .init(close: "Schließen", copy: "Kopieren", copied: "Kopiert", save: "Sichern…",
                         openInPreview: "In Vorschau öffnen", fit: "Einpassen", zoomIn: "Vergrößern",
                         zoomOut: "Verkleinern", loading: "Volle Größe wird geladen", untitled: "Bild")
        case .fr:
            return .init(close: "Fermer", copy: "Copier", copied: "Copié", save: "Enregistrer…",
                         openInPreview: "Ouvrir dans Aperçu", fit: "Ajuster", zoomIn: "Agrandir", zoomOut: "Réduire",
                         loading: "Chargement en taille réelle", untitled: "Image")
        case .it:
            return .init(close: "Chiudi", copy: "Copia", copied: "Copiato", save: "Salva…",
                         openInPreview: "Apri in Anteprima", fit: "Adatta", zoomIn: "Ingrandisci", zoomOut: "Riduci",
                         loading: "Caricamento a dimensione intera", untitled: "Immagine")
        case .ja:
            return .init(close: "閉じる", copy: "コピー", copied: "コピーしました", save: "保存…",
                         openInPreview: "プレビューで開く", fit: "全体表示", zoomIn: "拡大", zoomOut: "縮小",
                         loading: "原寸を読み込み中", untitled: "画像")
        case .ko:
            return .init(close: "닫기", copy: "복사", copied: "복사됨", save: "저장…", openInPreview: "미리보기에서 열기",
                         fit: "맞춤", zoomIn: "확대", zoomOut: "축소", loading: "원본 크기 불러오는 중", untitled: "이미지")
        case .uk:
            return .init(close: "Закрити", copy: "Скопіювати", copied: "Скопійовано", save: "Зберегти…",
                         openInPreview: "Відкрити в Перегляді", fit: "Вмістити", zoomIn: "Збільшити",
                         zoomOut: "Зменшити", loading: "Завантаження повного розміру", untitled: "Зображення")
        case .zhHans:
            return .init(close: "关闭", copy: "拷贝", copied: "已拷贝", save: "存储…", openInPreview: "在“预览”中打开",
                         fit: "适合", zoomIn: "放大", zoomOut: "缩小", loading: "正在载入原始大小", untitled: "图像")
        case .zhTW:
            return .init(close: "關閉", copy: "拷貝", copied: "已拷貝", save: "儲存…", openInPreview: "在「預覽程式」中打開",
                         fit: "符合", zoomIn: "放大", zoomOut: "縮小", loading: "正在載入原始大小", untitled: "影像")
        case .zhHK:
            return .init(close: "關閉", copy: "拷貝", copied: "已拷貝", save: "儲存…", openInPreview: "在「預覽程式」中打開",
                         fit: "符合", zoomIn: "放大", zoomOut: "縮小", loading: "正在載入原始大小", untitled: "影像")
        }
    }
}
