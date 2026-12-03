//! Petites aides WinRT partagées : HTTP (client de Windows : proxy et certificats du système,
//! aucune bibliothèque réseau en plus) et OCR hors ligne (moteur intégré à Windows).

/// Initialise COM (multithread) pour le thread courant. Sans effet si déjà fait.
pub fn com_init() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
}

/// GET → texte. Erreur lisible en français.
/// Client principal : ureq (Rust) avec les certificats de Windows. Le client HTTP de Windows
/// (WinRT) était trop strict chez certains (erreur 0x80072F8F, connexion sécurisée refusée, par
/// ex. derrière un antivirus qui inspecte le trafic) ; il reste en secours.
pub fn http_get(url: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("SolaOS/0.1")
        .build();
    match agent.get(url).call() {
        Ok(resp) => resp.into_string().map_err(|e| format!("réseau : {e}")),
        // Erreur HTTP (404…) : le serveur a répondu, inutile d'essayer un autre client.
        Err(ureq::Error::Status(code, _)) => Err(format!("réseau : HTTP {code}")),
        Err(e) => {
            crate::config::log(&format!("ureq : {e} — essai avec le client de Windows"));
            http_get_winrt(url).map_err(|w| format!("{w} (ureq : {e})"))
        }
    }
}

#[cfg(windows)]
fn http_get_winrt(url: &str) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Foundation::Uri;
    use windows::Web::Http::HttpClient;
    com_init();
    let run = || -> windows::core::Result<String> {
        let client = HttpClient::new()?;
        let _ = client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("SolaOS/0.1"));
        let uri = Uri::CreateUri(&HSTRING::from(url))?;
        Ok(client.GetStringAsync(&uri)?.join()?.to_string())
    };
    run().map_err(|e| {
        // Windows ne donne pas toujours de texte : on ajoute le code d'erreur pour pouvoir diagnostiquer.
        let msg = e.message().trim().to_string();
        let code = e.code().0 as u32;
        if msg.is_empty() { format!("réseau indisponible (code 0x{code:08X})") } else { format!("réseau : {msg} (0x{code:08X})") }
    })
}

#[cfg(not(windows))]
fn http_get_winrt(_: &str) -> Result<String, String> {
    Err("Windows uniquement".into())
}

/// Texte d'une image PNG/JPEG via l'OCR de Windows (langues installées sur le PC).
#[cfg(windows)]
pub fn ocr(image_bytes: &[u8]) -> Option<String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    com_init();
    let run = || -> windows::core::Result<String> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(image_bytes)?;
        let store: windows_future::IAsyncOperation<u32> = windows::core::Interface::cast(&writer.StoreAsync()?)?;
        store.join()?;
        writer.FlushAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let bitmap = decoder
            .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
            .join()?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            lines.push(line.Text()?.to_string());
        }
        Ok(lines.join("\n"))
    };
    run().ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
pub fn ocr(_: &[u8]) -> Option<String> {
    None
}
