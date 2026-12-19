//! Interface translations: English, German, Spanish, Turkish and Persian.
//!
//! Every string lives in [`TABLE`] as `[en, de, es, tr, fa]`. `{}` marks where a
//! value is inserted. An empty entry falls back to English.

use funki::core::model::Language;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

static CURRENT: AtomicU8 = AtomicU8::new(0);

fn index(language: Language) -> u8 {
    match language.resolve() {
        Language::German => 1,
        Language::Spanish => 2,
        Language::Turkish => 3,
        Language::Persian => 4,
        _ => 0,
    }
}

pub fn set_language(language: Language) {
    CURRENT.store(index(language), Ordering::Relaxed);
}

fn table() -> &'static HashMap<&'static str, [&'static str; 5]> {
    static MAP: OnceLock<HashMap<&'static str, [&'static str; 5]>> = OnceLock::new();
    MAP.get_or_init(|| TABLE.iter().copied().collect())
}

/// Look up a string in the current language.
pub fn t(key: &'static str) -> &'static str {
    match table().get(key) {
        Some(row) => {
            let text = row[usize::from(CURRENT.load(Ordering::Relaxed))];
            if text.is_empty() { row[0] } else { text }
        }
        None => {
            debug_assert!(false, "missing translation key {key}");
            key
        }
    }
}

/// Look up a string and fill its `{}` markers with `args`, in order.
pub fn tf(key: &'static str, args: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = t(key);
    let mut args = args.iter();
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        if let Some(a) = args.next() {
            out.push_str(&a.to_string());
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

#[rustfmt::skip]
const TABLE: &[(&str, [&str; 5])] = &[
    ("accent.lavender", ["Lavender", "Lavendel", "Lavanda", "Lavanta", "اسطوخودوس"]),
    ("accent.mint", ["Mint", "Minze", "Menta", "Nane", "نعنایی"]),
    ("accent.peach", ["Peach", "Pfirsich", "Melocotón", "Şeftali", "هلویی"]),
    ("accent.rose", ["Rose", "Rosé", "Rosa", "Gül", "گلبهی"]),
    ("accent.sky", ["Sky", "Himmel", "Cielo", "Gökyüzü", "آسمانی"]),
    ("act.back", ["Back", "Zurück", "Atrás", "Geri", "بازگشت"]),
    ("act.cancel", ["Cancel", "Abbrechen", "Cancelar", "İptal", "انصراف"]),
    ("act.clear", ["Clear", "Aufheben", "Quitar", "Temizle", "پاک کردن"]),
    ("act.create", ["Create", "Erstellen", "Crear", "Oluştur", "ایجاد"]),
    ("act.delete", ["Delete", "Löschen", "Eliminar", "Sil", "حذف"]),
    ("act.done", ["Done", "Fertig", "Listo", "Bitti", "پایان"]),
    ("study.edit", ["Edit this card or add a note (E)", "Karte bearbeiten oder Notiz hinzufügen (E)", "Editar esta tarjeta o añadir una nota (E)", "Bu kartı düzenle veya not ekle (E)", "ویرایش این کارت یا افزودن یادداشت (E)"]),
    ("act.edit", ["Edit","Bearbeiten","Editar","Düzenle","ویرایش"]),
    ("act.close", ["Close","Schließen","Cerrar","Kapat","بستن"]),
    ("act.ok", ["OK", "OK", "Aceptar", "Tamam", "تأیید"]),
    ("act.reset", ["Reset", "Zurücksetzen", "Restablecer", "Sıfırla", "بازنشانی"]),
    ("act.save", ["Save", "Speichern", "Guardar", "Kaydet", "ذخیره"]),
    ("act.undo", ["Undo", "Rückgängig", "Deshacer", "Geri al", "واگرد"]),
    ("browse.delete_title", ["Delete the selected cards ({})?", "Ausgewählte Karten löschen ({})?", "¿Eliminar las tarjetas seleccionadas ({})?", "Seçili kartlar silinsin mi? ({})", "حذف {} کارت انتخاب‌شده؟"]),
    ("browse.deleted", ["Cards deleted: {}", "Gelöschte Karten: {}", "Tarjetas eliminadas: {}", "Silinen kartlar: {}", "کارت‌های حذف‌شده: {}"]),
    ("browse.empty", ["This deck has no cards yet. Add your first card.", "Dieses Deck hat noch keine Karten. Füge die erste hinzu.", "Este mazo aún no tiene tarjetas. Añade la primera.", "Bu destede henüz kart yok. İlk kartı ekle.", "این دسته هنوز کارتی ندارد. اولین کارت را اضافه کنید."]),
    ("browse.move", ["Move", "Verschieben", "Mover", "Taşı", "انتقال"]),
    ("browse.move_title", ["Move the selected cards ({}) to…", "Ausgewählte Karten ({}) verschieben nach …", "Mover las tarjetas seleccionadas ({}) a…", "Seçili kartlar ({}) şuraya taşınsın…", "انتقال {} کارت انتخاب‌شده به…"]),
    ("browse.no_match", ["No cards match your search.", "Keine Karten passen zur Suche.", "Ninguna tarjeta coincide con la búsqueda.", "Aramayla eşleşen kart yok.", "کارتی با جست‌وجوی شما مطابقت ندارد."]),
    ("browse.search", ["Search terms, meanings, tags", "Begriffe, Bedeutungen, Tags suchen", "Buscar términos, significados, etiquetas", "Terim, anlam, etiket ara", "جست‌وجوی واژه، معنی، برچسب"]),
    ("browse.select_all", ["Select all", "Alle auswählen", "Seleccionar todo", "Tümünü seç", "انتخاب همه"]),
    ("browse.selected", ["Selected: {}", "Ausgewählt: {}", "Seleccionadas: {}", "Seçili: {}", "انتخاب‌شده: {}"]),
    ("card.locked", ["This side is an image-occlusion picture. Its masks can't be edited here, but you can edit the other side.", "Diese Seite ist ein Bild mit Abdeckungen. Die Abdeckungen lassen sich hier nicht bearbeiten, die andere Seite schon.", "Este lado es una imagen con máscaras. Las máscaras no se pueden editar aquí, pero sí el otro lado.", "Bu yüz, maskeli bir resimdir. Maskeler burada düzenlenemez, ancak diğer yüz düzenlenebilir.", "این روی کارت یک تصویر پوشانده‌شده است. پوشش‌ها را اینجا نمی‌توان ویرایش کرد، ولی روی دیگر قابل ویرایش است."]),
    ("card.lossy", ["Formatting such as bold or tables from the original card is simplified when you save.", "Formatierungen wie Fett oder Tabellen der ursprünglichen Karte werden beim Speichern vereinfacht.", "El formato original, como negritas o tablas, se simplifica al guardar.", "Orijinal kartın kalın yazı veya tablo gibi biçimleri kaydederken sadeleştirilir.", "قالب‌بندی کارت اصلی مانند پررنگ یا جدول هنگام ذخیره ساده می‌شود."]),
    ("card.remove_file", ["Remove attachment", "Anhang entfernen", "Quitar adjunto", "Eki kaldır", "حذف پیوست"]),
    ("card.err_term", ["The term can't be empty.", "Der Begriff darf nicht leer sein.", "El término no puede estar vacío.", "Terim boş olamaz.", "واژه نمی‌تواند خالی باشد."]),
    ("card.err_meaning", ["The meaning can't be empty.", "Die Bedeutung darf nicht leer sein.", "El significado no puede estar vacío.", "Anlam boş olamaz.", "معنی نمی‌تواند خالی باشد."]),
    ("view.title", ["Card {} of {}", "Karte {} von {}", "Tarjeta {} de {}", "Kart {} / {}", "کارت {} از {}"]),
    ("view.prev", ["Previous card", "Vorherige Karte", "Tarjeta anterior", "Önceki kart", "کارت قبلی"]),
    ("view.next", ["Next card", "Nächste Karte", "Tarjeta siguiente", "Sonraki kart", "کارت بعدی"]),
    ("view.flip", ["Flip", "Umdrehen", "Girar", "Çevir", "برگرداندن"]),
    ("view.open", ["View card", "Karte ansehen", "Ver tarjeta", "Kartı göster", "نمایش کارت"]),
    ("nav.tests", ["Tests", "Tests", "Pruebas", "Testler", "آزمون‌ها"]),
    ("deck.test", ["Test this deck", "Dieses Deck testen", "Probar este mazo", "Bu desteyi test et", "آزمون این دسته"]),
    ("test.pace", ["You usually need about {} s per question.", "Du brauchst meist etwa {} s pro Frage.", "Sueles necesitar unos {} s por pregunta.", "Genellikle soru başına yaklaşık {} sn harcıyorsun.", "معمولاً برای هر سؤال حدود {} ثانیه لازم دارید."]),
    ("test.per_question", ["{} s per question", "{} s pro Frage", "{} s por pregunta", "soru başına {} sn", "{} ثانیه برای هر سؤال"]),
    ("test.title", ["Test yourself", "Teste dich selbst", "Ponte a prueba", "Kendini sına", "خودتان را بیازمایید"]),
    ("test.subtitle", ["Pick a deck and the number of questions. Each card is asked at most once, as a term or as a meaning, chosen at random. The answer key comes at the end.", "Wähle ein Deck und die Anzahl der Fragen. Jede Karte wird höchstens einmal gefragt, zufällig als Begriff oder als Bedeutung. Die Lösungen gibt es am Ende.", "Elige un mazo y el número de preguntas. Cada tarjeta se pregunta como mucho una vez, al azar como término o como significado. Las respuestas aparecen al final.", "Bir deste ve soru sayısı seç. Her kart en fazla bir kez, rastgele terim veya anlam olarak sorulur. Cevap anahtarı sonda gösterilir.", "یک دسته و تعداد پرسش‌ها را انتخاب کنید. هر کارت حداکثر یک بار و به‌صورت تصادفی از روی واژه یا معنی پرسیده می‌شود. پاسخ‌نامه در پایان نشان داده می‌شود."]),
    ("test.deck", ["Deck", "Deck", "Mazo", "Deste", "دسته"]),
    ("test.size", ["Number of questions", "Anzahl der Fragen", "Número de preguntas", "Soru sayısı", "تعداد پرسش‌ها"]),
    ("test.start", ["Start test", "Test starten", "Empezar prueba", "Testi başlat", "شروع آزمون"]),
    ("test.shortfall", ["This deck has only {} usable cards, so the test will have {} questions. No card is asked twice.", "Dieses Deck hat nur {} nutzbare Karten, der Test hat daher {} Fragen. Keine Karte wird doppelt gefragt.", "Este mazo solo tiene {} tarjetas utilizables, así que la prueba tendrá {} preguntas. Ninguna tarjeta se repite.", "Bu destede yalnızca {} kullanılabilir kart var; test {} soru içerecek. Hiçbir kart iki kez sorulmaz.", "این دسته فقط {} کارت قابل‌استفاده دارد، پس آزمون {} پرسش خواهد داشت. هیچ کارتی دو بار پرسیده نمی‌شود."]),
    ("test.excluded", ["{} cards can't be used in tests (an empty side or an image-occlusion picture).", "{} Karten können nicht in Tests verwendet werden (leere Seite oder Bild mit Abdeckungen).", "{} tarjetas no se pueden usar en las pruebas (un lado vacío o una imagen con máscaras).", "{} kart testlerde kullanılamaz (boş bir yüz veya maskeli resim).", "{} کارت در آزمون قابل‌استفاده نیست (روی خالی یا تصویر پوشانده‌شده)."]),
    ("test.too_few", ["A test needs at least 2 usable cards with different answers.", "Ein Test braucht mindestens 2 nutzbare Karten mit unterschiedlichen Antworten.", "Una prueba necesita al menos 2 tarjetas utilizables con respuestas distintas.", "Bir test için farklı cevaplara sahip en az 2 kullanılabilir kart gerekir.", "آزمون دست‌کم به ۲ کارت قابل‌استفاده با پاسخ‌های متفاوت نیاز دارد."]),
    ("test.no_decks", ["Create or import a deck first, then come back to test yourself.", "Erstelle oder importiere zuerst ein Deck und komm dann zurück.", "Crea o importa primero un mazo y vuelve para ponerte a prueba.", "Önce bir deste oluştur veya içe aktar, sonra buraya dön.", "ابتدا یک دسته بسازید یا وارد کنید و سپس برگردید."]),
    ("view.cards", ["Cards view", "Kartenansicht", "Vista de tarjetas", "Kart görünümü", "نمای کارتی"]),
    ("view.list", ["List view", "Listenansicht", "Vista de lista", "Liste görünümü", "نمای فهرست"]),
    ("view.grid", ["Grid view", "Rasteransicht", "Vista de cuadrícula", "Izgara görünümü", "نمای شبکه‌ای"]),
    ("sort.label", ["Order", "Reihenfolge", "Orden", "Sıra", "ترتیب"]),
    ("sort.custom", ["My order", "Meine Reihenfolge", "Mi orden", "Benim sıram", "ترتیب من"]),
    ("sort.name", ["Name", "Name", "Nombre", "Ad", "نام"]),
    ("sort.recent", ["Newest first", "Neueste zuerst", "Más recientes", "En yeni önce", "جدیدترین"]),
    ("sort.progress", ["Most learned", "Am weitesten gelernt", "Más aprendidos", "En çok öğrenilen", "بیشترین یادگیری"]),
    ("sort.size", ["Most cards", "Meiste Karten", "Más tarjetas", "En çok kart", "بیشترین کارت"]),
    ("sort.hint", ["Drag the grip at the left of a deck to put it where you want it, or use its menu.", "Ziehe den Griff links an einem Stapel, um ihn zu verschieben, oder nutze sein Menü.", "Arrastra el asa de un mazo para colocarlo donde quieras, o usa su menú.", "Bir destenin solundaki tutamağı sürükleyerek istediğin yere koy veya menüsünü kullan.", "دستگیره کنار هر دسته را بکشید تا هرجا می‌خواهید قرارش دهید، یا از منوی آن استفاده کنید."]),
    ("sort.drag", ["Drag to rearrange", "Zum Verschieben ziehen", "Arrastra para reordenar", "Yeniden sıralamak için sürükle", "برای جابجایی بکشید"]),
    ("deck.move_up", ["Move up", "Nach oben", "Subir", "Yukarı taşı", "انتقال به بالا"]),
    ("deck.move_down", ["Move down", "Nach unten", "Bajar", "Aşağı taşı", "انتقال به پایین"]),
    ("deck.move_top", ["Move to top", "Ganz nach oben", "Mover al principio", "En başa taşı", "انتقال به ابتدا"]),
    ("deck.move_bottom", ["Move to bottom", "Ganz nach unten", "Mover al final", "En sona taşı", "انتقال به انتها"]),
    ("deck.collapse", ["Hide sub-decks", "Unterstapel ausblenden", "Ocultar subdecks", "Alt desteleri gizle", "پنهان کردن زیردسته‌ها"]),
    ("deck.expand", ["Show sub-decks", "Unterstapel anzeigen", "Mostrar subdecks", "Alt desteleri göster", "نمایش زیردسته‌ها"]),
    ("deck.collapse_all", ["Fold all", "Alle einklappen", "Plegar todo", "Tümünü daralt", "بستن همه"]),
    ("deck.expand_all", ["Unfold all", "Alle ausklappen", "Desplegar todo", "Tümünü genişlet", "باز کردن همه"]),
    ("deck.subdecks", ["{} sub-decks", "{} Unterstapel", "{} subdecks", "{} alt deste", "{} زیردسته"]),
    ("deck.delete_all", ["Delete all", "Alle löschen", "Eliminar todo", "Tümünü sil", "حذف همه"]),
    ("deck.delete_all_title", ["Delete all {} decks?", "Alle {} Stapel löschen?", "¿Eliminar los {} mazos?", "{} desteyi de sil?", "همه {} دسته حذف شود؟"]),
    ("deck.delete_all_body", ["This deletes all {} flashcards in {} decks, with their study progress. You can undo it right after.", "Das löscht alle {} Karteikarten in {} Stapeln samt Lernfortschritt. Du kannst es direkt danach rückgängig machen.", "Esto elimina las {} tarjetas de {} mazos, con su progreso. Puedes deshacerlo justo después.", "{} destedeki {} kartın hepsini ve çalışma ilerlemesini siler. Hemen ardından geri alabilirsin.", "این کار همه {} کارت در {} دسته را با پیشرفت مطالعه حذف می‌کند. بلافاصله می‌توانید واگردش کنید."]),
    ("deck.delete_all_go", ["Delete everything", "Alles löschen", "Eliminar todo", "Her şeyi sil", "حذف همه‌چیز"]),
    ("deck.deleted_all", ["All decks deleted.", "Alle Stapel gelöscht.", "Todos los mazos eliminados.", "Tüm desteler silindi.", "همه دسته‌ها حذف شدند."]),
    ("test.progress", ["Your progress", "Dein Fortschritt", "Tu progreso", "İlerlemen", "پیشرفت شما"]),
    ("test.progress_line", ["{} tests · average {}% · best {}%", "{} Tests · Schnitt {} % · Bestwert {} %", "{} pruebas · media {} % · mejor {} %", "{} test · ortalama %{} · en iyi %{}", "{} آزمون · میانگین {}٪ · بهترین {}٪"]),
    ("test.trend", ["Last 3 tests vs. the 3 before: {} points", "Letzte 3 Tests gegenüber den 3 davor: {} Punkte", "Últimas 3 pruebas frente a las 3 anteriores: {} puntos", "Son 3 test, öncekilere göre: {} puan", "۳ آزمون اخیر نسبت به ۳ آزمون قبل: {} امتیاز"]),
    ("test.reset_history", ["Reset history", "Verlauf zurücksetzen", "Borrar historial", "Geçmişi sıfırla", "بازنشانی تاریخچه"]),
    ("test.reset_title", ["Reset your test history?", "Testverlauf zurücksetzen?", "¿Borrar el historial de pruebas?", "Test geçmişi sıfırlansın mı?", "تاریخچه آزمون‌ها بازنشانی شود؟"]),
    ("test.reset_body", ["This removes all {} saved test results, with their answer keys and the charts built from them. Your cards and study progress stay as they are. You can undo it right after.", "Das entfernt alle {} gespeicherten Testergebnisse samt Lösungen und den daraus berechneten Diagrammen. Karten und Lernfortschritt bleiben unverändert. Du kannst es direkt danach rückgängig machen.", "Esto elimina los {} resultados guardados, con sus soluciones y los gráficos que se basan en ellos. Tus tarjetas y tu progreso de estudio no cambian. Puedes deshacerlo justo después.", "Kaydedilmiş {} test sonucunu, cevap anahtarlarını ve bunlardan çıkan grafikleri siler. Kartların ve çalışma ilerlemen aynı kalır. Hemen ardından geri alabilirsin.", "این کار همه {} نتیجه ذخیره‌شده را با پاسخ‌نامه و نمودارهای مربوط حذف می‌کند. کارت‌ها و پیشرفت مطالعه دست‌نخورده می‌مانند. بلافاصله می‌توانید واگردش کنید."]),
    ("test.reset_done", ["Test history reset.", "Testverlauf zurückgesetzt.", "Historial de pruebas borrado.", "Test geçmişi sıfırlandı.", "تاریخچه آزمون‌ها بازنشانی شد."]),
    ("test.feedback", ["Show the answer after each question", "Antwort nach jeder Frage zeigen", "Mostrar la respuesta tras cada pregunta", "Her sorudan sonra cevabı göster", "نمایش پاسخ پس از هر پرسش"]),
    ("test.feedback_hint", ["The answer locks and the right one turns green. Off: change answers freely and see everything at the end.", "Die Antwort wird gesperrt und die richtige leuchtet grün. Aus: Antworten frei ändern und alles am Ende sehen.", "La respuesta se bloquea y la correcta se pone en verde. Desactivado: cambia respuestas libremente y mira todo al final.", "Cevap kilitlenir ve doğrusu yeşile döner. Kapalıyken cevapları serbestçe değiştirir, her şeyi sonda görürsün.", "پاسخ قفل می‌شود و گزینه درست سبز می‌شود. خاموش: پاسخ‌ها را آزادانه عوض کنید و همه‌چیز را در پایان ببینید."]),
    ("test.right", ["Correct!", "Richtig!", "¡Correcto!", "Doğru!", "درست!"]),
    ("test.wrong_now", ["Not quite. The right answer is in green.", "Nicht ganz. Die richtige Antwort ist grün.", "Casi. La respuesta correcta está en verde.", "Tam değil. Doğru cevap yeşil.", "کامل نبود. پاسخ درست سبز است."]),
    ("test.keys", ["Keys: 1–4 choose · Enter or Tab next · Backspace back", "Tasten: 1–4 wählen · Enter oder Tab weiter · Rücktaste zurück", "Teclas: 1–4 elegir · Enter o Tab siguiente · Retroceso atrás", "Tuşlar: 1–4 seç · Enter veya Tab ileri · Geri tuşu geri", "کلیدها: ۱–۴ انتخاب · Enter یا Tab بعدی · Backspace قبلی"]),
    ("test.show_skipped", ["Skipped", "Übersprungen", "Sin responder", "Boş bırakılan", "بی‌پاسخ"]),
    ("test.your_answer_ok", ["Your answer was correct", "Deine Antwort war richtig", "Tu respuesta fue correcta", "Cevabın doğruydu", "پاسخ شما درست بود"]),
    ("test.recent", ["Recent tests", "Letzte Tests", "Pruebas recientes", "Son testler", "آزمون‌های اخیر"]),
    ("test.none_yet", ["No tests yet. Your results will appear here.", "Noch keine Tests. Deine Ergebnisse erscheinen hier.", "Aún no hay pruebas. Tus resultados aparecerán aquí.", "Henüz test yok. Sonuçların burada görünecek.", "هنوز آزمونی نداده‌اید. نتیجه‌ها اینجا نشان داده می‌شوند."]),
    ("test.question_of", ["Question {} of {}", "Frage {} von {}", "Pregunta {} de {}", "Soru {} / {}", "پرسش {} از {}"]),
    ("test.choose_meaning", ["Which meaning belongs to this term?", "Welche Bedeutung gehört zu diesem Begriff?", "¿Qué significado corresponde a este término?", "Bu terimin anlamı hangisi?", "کدام معنی به این واژه تعلق دارد؟"]),
    ("test.choose_term", ["Which term belongs to this meaning?", "Welcher Begriff gehört zu dieser Bedeutung?", "¿Qué término corresponde a este significado?", "Bu anlamın terimi hangisi?", "کدام واژه به این معنی تعلق دارد؟"]),
    ("test.previous", ["Previous", "Zurück", "Anterior", "Önceki", "قبلی"]),
    ("test.next", ["Next", "Weiter", "Siguiente", "Sonraki", "بعدی"]),
    ("test.finish", ["Finish test", "Test beenden", "Terminar prueba", "Testi bitir", "پایان آزمون"]),
    ("test.unanswered", ["{} unanswered", "{} unbeantwortet", "{} sin responder", "{} cevapsız", "{} بدون پاسخ"]),
    ("test.finish_title", ["Finish with unanswered questions?", "Mit unbeantworteten Fragen beenden?", "¿Terminar con preguntas sin responder?", "Cevapsız sorularla bitirilsin mi?", "با پرسش‌های بی‌پاسخ پایان یابد؟"]),
    ("test.finish_confirm", ["{} questions are still unanswered and will count as wrong.", "{} Fragen sind noch unbeantwortet und zählen als falsch.", "{} preguntas siguen sin responder y contarán como incorrectas.", "{} soru hâlâ cevapsız ve yanlış sayılacak.", "{} پرسش هنوز بی‌پاسخ است و نادرست حساب می‌شود."]),
    ("test.keep_going", ["Keep going", "Weitermachen", "Seguir", "Devam et", "ادامه"]),
    ("test.leave", ["Leave test", "Test verlassen", "Salir de la prueba", "Testten çık", "ترک آزمون"]),
    ("test.leave_confirm", ["Leave this test? Your answers so far will not be saved.", "Diesen Test verlassen? Deine bisherigen Antworten werden nicht gespeichert.", "¿Salir de esta prueba? Tus respuestas hasta ahora no se guardarán.", "Bu testten çıkılsın mı? Şimdiye kadarki cevapların kaydedilmeyecek.", "این آزمون ترک شود؟ پاسخ‌های تا اینجای شما ذخیره نمی‌شود."]),
    ("test.stay", ["Stay", "Bleiben", "Quedarme", "Kal", "ماندن"]),
    ("test.complete", ["Test complete", "Test abgeschlossen", "Prueba completada", "Test tamamlandı", "آزمون تمام شد"]),
    ("test.score", ["{} of {} correct", "{} von {} richtig", "{} de {} correctas", "{} / {} doğru", "{} از {} درست"]),
    ("test.skipped", ["{} skipped", "{} übersprungen", "{} omitidas", "{} atlandı", "{} ردشده"]),
    ("test.by_direction", ["By direction", "Nach Richtung", "Por dirección", "Yöne göre", "بر اساس جهت"]),
    ("test.term_to_meaning", ["Term → meaning", "Begriff → Bedeutung", "Término → significado", "Terim → anlam", "واژه ← معنی"]),
    ("test.meaning_to_term", ["Meaning → term", "Bedeutung → Begriff", "Significado → término", "Anlam → terim", "معنی ← واژه"]),
    ("test.answer_key", ["Answer key", "Lösungen", "Respuestas", "Cevap anahtarı", "پاسخ‌نامه"]),
    ("test.show_all", ["All", "Alle", "Todas", "Tümü", "همه"]),
    ("test.show_wrong", ["Wrong only", "Nur falsche", "Solo incorrectas", "Yalnızca yanlışlar", "فقط نادرست‌ها"]),
    ("test.your_answer", ["Your answer", "Deine Antwort", "Tu respuesta", "Cevabın", "پاسخ شما"]),
    ("test.correct_answer", ["Correct answer", "Richtige Antwort", "Respuesta correcta", "Doğru cevap", "پاسخ درست"]),
    ("test.not_answered", ["Not answered", "Nicht beantwortet", "Sin responder", "Cevaplanmadı", "بی‌پاسخ"]),
    ("test.retake_missed", ["Retake missed ({})", "Falsche wiederholen ({})", "Repetir falladas ({})", "Yanlışları tekrarla ({})", "تکرار نادرست‌ها ({})"]),
    ("test.new", ["New test", "Neuer Test", "Nueva prueba", "Yeni test", "آزمون تازه"]),
    ("test.to_setup", ["Back to tests", "Zurück zu den Tests", "Volver a las pruebas", "Testlere dön", "بازگشت به آزمون‌ها"]),
    ("test.delete_result", ["Delete this result", "Dieses Ergebnis löschen", "Eliminar este resultado", "Bu sonucu sil", "حذف این نتیجه"]),
    ("test.delete_again", ["Click again to delete", "Zum Löschen erneut klicken", "Haz clic otra vez para eliminar", "Silmek için tekrar tıkla", "برای حذف دوباره کلیک کنید"]),
    ("test.perfect", ["Perfect score!", "Volle Punktzahl!", "¡Puntuación perfecta!", "Tam puan!", "نمره کامل!"]),
    ("test.good", ["Great work.", "Sehr gut.", "Muy buen trabajo.", "Harika iş.", "عالی بود."]),
    ("test.ok", ["A good start. Review the ones you missed.", "Ein guter Anfang. Sieh dir die falschen noch einmal an.", "Un buen comienzo. Repasa las que fallaste.", "İyi bir başlangıç. Kaçırdıklarına göz at.", "شروع خوبی بود. موارد نادرست را مرور کنید."]),
    ("test.low", ["Keep practising, it will come.", "Übe weiter, es wird.", "Sigue practicando, ya saldrá.", "Çalışmaya devam et, olacak.", "تمرین را ادامه دهید، پیش می‌رود."]),
    ("reset.button", ["Reset deck", "Deck zurücksetzen", "Restablecer mazo", "Desteyi sıfırla", "بازنشانی دسته"]),
    ("reset.title", ["Reset \"{}\"", "\"{}\" zurücksetzen", "Restablecer \"{}\"", "\"{}\" sıfırlansın", "بازنشانی «{}»"]),
    ("reset.intro", ["Choose what to clear. Your cards are never deleted, and you can undo right afterwards.", "Wähle, was gelöscht wird. Deine Karten bleiben immer erhalten, und du kannst gleich danach rückgängig machen.", "Elige qué borrar. Tus tarjetas nunca se eliminan y puedes deshacerlo justo después.", "Neyin temizleneceğini seç. Kartların asla silinmez ve hemen ardından geri alabilirsin.", "انتخاب کنید چه چیزی پاک شود. کارت‌های شما هرگز حذف نمی‌شوند و بلافاصله می‌توانید واگرد کنید."]),
    ("reset.progress", ["Study progress (pass and repeat marks, unfinished session)", "Lernfortschritt (Bestanden/Wiederholen, unfertige Sitzung)", "Progreso de estudio (marcas de aprobado y repetir, sesión sin terminar)", "Çalışma ilerlemesi (geçti/tekrar işaretleri, bitmemiş oturum)", "پیشرفت مطالعه (نشانه‌های قبول و تکرار، جلسه نیمه‌تمام)"]),
    ("reset.gems", ["Gems and level", "Edelsteine und Level", "Gemas y nivel", "Mücevherler ve seviye", "جواهرها و سطح"]),
    ("reset.tests", ["Test results", "Testergebnisse", "Resultados de pruebas", "Test sonuçları", "نتیجه‌های آزمون"]),
    ("reset.summary", ["This will clear: {}.", "Das wird gelöscht: {}.", "Se borrará: {}.", "Temizlenecek: {}.", "پاک خواهد شد: {}."]),
    ("reset.part_cards", ["progress on {} cards", "Fortschritt bei {} Karten", "el progreso de {} tarjetas", "{} kartın ilerlemesi", "پیشرفت {} کارت"]),
    ("reset.part_session", ["an unfinished session", "eine unfertige Sitzung", "una sesión sin terminar", "bitmemiş bir oturum", "یک جلسه نیمه‌تمام"]),
    ("reset.part_gems", ["{} gems", "{} Edelsteine", "{} gemas", "{} mücevher", "{} جواهر"]),
    ("reset.part_tests", ["{} test results", "{} Testergebnisse", "{} resultados de pruebas", "{} test sonucu", "{} نتیجه آزمون"]),
    ("reset.nothing", ["Nothing to reset for the chosen options.", "Für die gewählten Optionen gibt es nichts zurückzusetzen.", "No hay nada que restablecer con las opciones elegidas.", "Seçilen seçenekler için sıfırlanacak bir şey yok.", "برای گزینه‌های انتخاب‌شده چیزی برای بازنشانی نیست."]),
    ("reset.edits", ["My edits to {} cards (go back to the original text)", "Meine Änderungen an {} Karten (Originaltext wiederherstellen)", "Mis ediciones en {} tarjetas (volver al texto original)", "{} karttaki düzenlemelerim (özgün metne dön)", "ویرایش‌های من در {} کارت (بازگشت به متن اصلی)"]),
    ("reset.part_time", ["{} of practice time", "{} Übungszeit", "{} de tiempo de práctica", "{} çalışma süresi", "{} زمان تمرین"]),
    ("reset.part_edits", ["your edits on {} cards", "deine Änderungen an {} Karten", "tus ediciones en {} tarjetas", "{} karttaki düzenlemelerin", "ویرایش‌های شما در {} کارت"]),
    ("time.s", ["s", "s", "s", "sn", "ث"]),
    ("time.min", ["min", "Min.", "min", "dk", "دقیقه"]),
    ("time.h", ["h", "Std.", "h", "sa", "ساعت"]),
    ("time.days", ["days", "Tage", "días", "gün", "روز"]),
    ("time.practised", ["Practice time", "Übungszeit", "Tiempo de práctica", "Çalışma süresi", "زمان تمرین"]),
    ("time.completed", ["Completed after {}", "Abgeschlossen nach {}", "Completado en {}", "{} sürede tamamlandı", "تکمیل پس از {}"]),
    ("goal.title", ["Set a practice goal", "Übungsziel festlegen", "Fija una meta de práctica", "Bir çalışma hedefi belirle", "یک هدف تمرین تعیین کنید"]),
    ("goal.intro", ["How many new cards do you want to learn per round? When you reach the goal you can take a quick test on exactly those cards.", "Wie viele neue Karten möchtest du pro Runde lernen? Hast du das Ziel erreicht, kannst du einen Schnelltest genau zu diesen Karten machen.", "¿Cuántas tarjetas nuevas quieres aprender por ronda? Al alcanzar la meta puedes hacer una prueba rápida de esas tarjetas.", "Tur başına kaç yeni kart öğrenmek istiyorsun? Hedefe ulaşınca tam bu kartlarla hızlı bir test yapabilirsin.", "در هر دور چند کارت جدید می‌خواهید یاد بگیرید؟ با رسیدن به هدف می‌توانید روی همان کارت‌ها یک آزمون سریع بدهید."]),
    ("goal.cards", ["{} cards", "{} Karten", "{} tarjetas", "{} kart", "{} کارت"]),
    ("goal.none", ["No goal: the whole deck in one go", "Kein Ziel: das ganze Deck auf einmal", "Sin meta: todo el mazo de una vez", "Hedef yok: tüm deste tek seferde", "بدون هدف: کل دسته یکجا"]),
    ("goal.change", ["You can change this any time in Settings.", "Du kannst das jederzeit in den Einstellungen ändern.", "Puedes cambiarlo cuando quieras en Ajustes.", "Bunu istediğin zaman Ayarlar'dan değiştirebilirsin.", "هر زمان می‌توانید آن را در تنظیمات تغییر دهید."]),
    ("settings.goal", ["Cards per practice round", "Karten pro Übungsrunde", "Tarjetas por ronda de práctica", "Çalışma turu başına kart", "کارت در هر دور تمرین"]),
    ("settings.goal_ask", ["Ask me", "Nachfragen", "Preguntar", "Bana sor", "بپرس"]),
    ("round.test_intro", ["You practised {} cards. Want to check what stuck?", "Du hast {} Karten geübt. Möchtest du prüfen, was hängen geblieben ist?", "Practicaste {} tarjetas. ¿Quieres comprobar qué se quedó?", "{} kart çalıştın. Neyin akılda kaldığını görmek ister misin?", "{} کارت تمرین کردید. می‌خواهید ببینید چه چیزی یاد گرفته‌اید؟"]),
    ("round.test", ["Take a quick test ({} questions)", "Schnelltest machen ({} Fragen)", "Hacer una prueba rápida ({} preguntas)", "Hızlı test yap ({} soru)", "آزمون سریع ({} سؤال)"]),
    ("round.next", ["Next {} new cards", "Nächste {} neue Karten", "Siguientes {} tarjetas nuevas", "Sonraki {} yeni kart", "{} کارت جدید بعدی"]),
    ("round.again", ["Practise these again", "Diese nochmal üben", "Practicar estas de nuevo", "Bunları tekrar çalış", "دوباره تمرین همین‌ها"]),
    ("round.exit", ["Exit practice", "Üben beenden", "Salir de la práctica", "Çalışmadan çık", "خروج از تمرین"]),
    ("round.after_title", ["Quick test done", "Schnelltest erledigt", "Prueba rápida terminada", "Hızlı test bitti", "آزمون سریع تمام شد"]),
    ("round.after_text", ["Go back to these cards, move on to new ones, or stop here.", "Zurück zu diesen Karten, weiter mit neuen oder hier aufhören.", "Vuelve a estas tarjetas, pasa a nuevas o termina aquí.", "Bu kartlara dön, yenilerine geç ya da burada bırak.", "به همین کارت‌ها برگردید، به کارت‌های جدید بروید یا همین‌جا متوقف شوید."]),
    ("reset.confirm", ["Reset", "Zurücksetzen", "Restablecer", "Sıfırla", "بازنشانی"]),
    ("reset.done", ["\"{}\" was reset.", "\"{}\" wurde zurückgesetzt.", "Se restableció \"{}\".", "\"{}\" sıfırlandı.", "«{}» بازنشانی شد."]),
    ("stats.tests_title", ["Tests", "Tests", "Pruebas", "Testler", "آزمون‌ها"]),
    ("stats.no_tests", ["Take a test to see which decks and flashcards are hardest for you.", "Mach einen Test, um zu sehen, welche Decks und Karten dir am schwersten fallen.", "Haz una prueba para ver qué mazos y tarjetas te resultan más difíciles.", "Hangi deste ve kartların sana zor geldiğini görmek için bir test çöz.", "یک آزمون بدهید تا ببینید کدام دسته‌ها و کارت‌ها برایتان سخت‌ترند."]),
    ("stats.take_test", ["Take a test", "Test machen", "Hacer una prueba", "Test çöz", "آزمون بدهید"]),
    ("stats.tests_taken", ["Tests taken", "Absolvierte Tests", "Pruebas realizadas", "Çözülen testler", "آزمون‌های انجام‌شده"]),
    ("stats.questions_answered", ["Questions answered", "Beantwortete Fragen", "Preguntas respondidas", "Cevaplanan sorular", "پرسش‌های پاسخ‌داده‌شده"]),
    ("stats.correct_count", ["{} correct", "{} richtig", "{} correctas", "{} doğru", "{} درست"]),
    ("stats.avg_score", ["Average score", "Durchschnitt", "Puntuación media", "Ortalama puan", "میانگین نمره"]),
    ("stats.best_score", ["Best score", "Beste Punktzahl", "Mejor puntuación", "En yüksek puan", "بهترین نمره"]),
    ("stats.insight_terms_harder", ["Finding the term from its meaning is harder for you ({}% right) than finding the meaning from the term ({}%). Try studying from meaning to term.", "Den Begriff aus der Bedeutung zu finden fällt dir schwerer ({}% richtig) als die Bedeutung zum Begriff ({}%). Übe auch von der Bedeutung zum Begriff.", "Encontrar el término a partir del significado te cuesta más ({}% de aciertos) que encontrar el significado a partir del término ({}%). Prueba a estudiar del significado al término.", "Anlamdan terimi bulmak ({}% doğru), terimden anlamı bulmaktan ({}%) sana daha zor geliyor. Anlamdan terime doğru da çalışmayı dene.", "پیدا کردن واژه از روی معنی ({}٪ درست) برایتان سخت‌تر از پیدا کردن معنی از روی واژه ({}٪) است. از معنی به واژه هم مطالعه کنید."]),
    ("stats.insight_meanings_harder", ["Finding the meaning from its term is harder for you ({}% right) than finding the term from the meaning ({}%).", "Die Bedeutung zum Begriff zu finden fällt dir schwerer ({}% richtig) als den Begriff zur Bedeutung ({}%).", "Encontrar el significado a partir del término te cuesta más ({}% de aciertos) que encontrar el término a partir del significado ({}%).", "Terimden anlamı bulmak ({}% doğru), anlamdan terimi bulmaktan ({}%) sana daha zor geliyor.", "پیدا کردن معنی از روی واژه ({}٪ درست) برایتان سخت‌تر از پیدا کردن واژه از روی معنی ({}٪) است."]),
    ("stats.trend_up", ["Your scores are rising: +{} points compared with your earlier tests.", "Deine Ergebnisse steigen: +{} Punkte gegenüber früheren Tests.", "Tus puntuaciones suben: +{} puntos respecto a tus pruebas anteriores.", "Puanların yükseliyor: önceki testlere göre +{} puan.", "نمره‌های شما بالا می‌رود: {}+ امتیاز نسبت به آزمون‌های قبلی."]),
    ("stats.trend_down", ["Your scores dipped by {} points compared with your earlier tests.", "Deine Ergebnisse sind um {} Punkte gegenüber früheren Tests gesunken.", "Tus puntuaciones bajaron {} puntos respecto a tus pruebas anteriores.", "Puanların önceki testlere göre {} puan düştü.", "نمره‌های شما نسبت به آزمون‌های قبلی {} امتیاز کاهش یافته است."]),
    ("stats.trend_flat", ["Your scores have been steady lately.", "Deine Ergebnisse sind zuletzt stabil.", "Tus puntuaciones se mantienen estables.", "Puanların son zamanlarda sabit.", "نمره‌های شما اخیراً ثابت بوده است."]),
    ("stats.hardest_tests", ["Hardest tests", "Schwerste Tests", "Pruebas más difíciles", "En zor testler", "دشوارترین آزمون‌ها"]),
    ("stats.hardest_tests_sub", ["The lowest scores first.", "Die niedrigsten Ergebnisse zuerst.", "Primero las puntuaciones más bajas.", "Önce en düşük puanlar.", "ابتدا کمترین نمره‌ها."]),
    ("stats.hardest_decks", ["Hardest decks", "Schwerste Decks", "Mazos más difíciles", "En zor desteler", "دشوارترین دسته‌ها"]),
    ("stats.hardest_decks_sub", ["Share of questions answered correctly, for decks with at least {} answers.", "Anteil richtig beantworteter Fragen, für Decks mit mindestens {} Antworten.", "Porcentaje de preguntas acertadas, en mazos con al menos {} respuestas.", "Doğru cevaplanan soruların oranı; en az {} cevabı olan desteler.", "درصد پرسش‌های درست‌پاسخ‌داده‌شده، برای دسته‌هایی با دست‌کم {} پاسخ."]),
    ("stats.decks_more", ["Answer a few more questions to rank decks.", "Beantworte noch ein paar Fragen, um Decks zu vergleichen.", "Responde algunas preguntas más para clasificar los mazos.", "Desteleri sıralamak için biraz daha soru cevapla.", "برای رتبه‌بندی دسته‌ها به چند پرسش دیگر پاسخ دهید."]),
    ("stats.deck_tests", ["{} tests", "{} Tests", "{} pruebas", "{} test", "{} آزمون"]),
    ("stats.deck_answers", ["{} answers", "{} Antworten", "{} respuestas", "{} cevap", "{} پاسخ"]),
    ("stats.hardest_cards", ["Top 10 hardest flashcards", "Die 10 schwersten Karten", "Las 10 tarjetas más difíciles", "En zor 10 kart", "۱۰ فلش‌کارت دشوار"]),
    ("stats.hardest_cards_sub", ["Front and back count as one card. Ranked by error rate, adjusted so a card asked only once can't outrank one you keep missing.", "Vorder- und Rückseite zählen als eine Karte. Sortiert nach Fehlerquote, angepasst, damit eine nur einmal gefragte Karte nicht vor einer oft verfehlten steht.", "Anverso y reverso cuentan como una tarjeta. Ordenadas por tasa de error, ajustada para que una tarjeta preguntada una sola vez no supere a una que fallas a menudo.", "Ön ve arka yüz tek kart sayılır. Hata oranına göre sıralanır; yalnızca bir kez sorulan kart, sık kaçırdığın bir kartın önüne geçmez.", "روی کارت و پشت آن یک کارت حساب می‌شود. بر اساس نرخ خطا رتبه‌بندی شده و طوری تعدیل شده که کارتی که فقط یک بار پرسیده شده از کارتی که مدام اشتباه می‌کنید جلو نیفتد."]),
    ("stats.no_misses", ["No missed cards yet. Nice work!", "Noch keine falschen Karten. Gut gemacht!", "Aún no hay tarjetas falladas. ¡Buen trabajo!", "Henüz yanlış kart yok. Aferin!", "هنوز کارت اشتباهی ندارید. آفرین!"]),
    ("stats.card_misses", ["Missed {} of {}", "{} von {} falsch", "Fallaste {} de {}", "{} / {} yanlış", "{} از {} اشتباه"]),
    ("stats.card_dirs", ["Term → meaning: {} of {} missed  ·  Meaning → term: {} of {} missed", "Begriff → Bedeutung: {} von {} falsch  ·  Bedeutung → Begriff: {} von {} falsch", "Término → significado: {} de {} falladas  ·  Significado → término: {} de {} falladas", "Terim → anlam: {} / {} yanlış  ·  Anlam → terim: {} / {} yanlış", "واژه ← معنی: {} از {} اشتباه  ·  معنی ← واژه: {} از {} اشتباه"]),
    ("stats.card_deleted", ["card deleted", "Karte gelöscht", "tarjeta eliminada", "kart silindi", "کارت حذف شده"]),
    ("card.add", ["Add card", "Karte hinzufügen", "Añadir tarjeta", "Kart ekle", "افزودن کارت"]),
    ("card.attach_image", ["Image", "Bild", "Imagen", "Resim", "تصویر"]),
    ("card.attach_sound", ["Sound", "Ton", "Sonido", "Ses", "صدا"]),
    ("card.deck", ["Deck", "Deck", "Mazo", "Deste", "دسته"]),
    ("card.duplicate", ["A card with this term already exists in this deck.", "Eine Karte mit diesem Begriff gibt es in diesem Deck schon.", "Ya existe una tarjeta con este término en el mazo.", "Bu destede aynı terime sahip bir kart zaten var.", "کارتی با این واژه از قبل در این دسته وجود دارد."]),
    ("card.edit", ["Edit card", "Karte bearbeiten", "Editar tarjeta", "Kartı düzenle", "ویرایش کارت"]),
    ("card.meaning", ["Meaning", "Bedeutung", "Significado", "Anlam", "معنی"]),
    ("card.save_another", ["Save & add another", "Speichern & weitere", "Guardar y añadir otra", "Kaydet ve yenisini ekle", "ذخیره و افزودن بعدی"]),
    ("card.saved", ["Card saved", "Karte gespeichert", "Tarjeta guardada", "Kart kaydedildi", "کارت ذخیره شد"]),
    ("card.tags", ["Tags", "Tags", "Etiquetas", "Etiketler", "برچسب‌ها"]),
    ("card.tags_hint", ["separate with spaces", "mit Leerzeichen trennen", "separa con espacios", "boşlukla ayır", "با فاصله جدا کنید"]),
    ("card.term", ["Term", "Begriff", "Término", "Terim", "واژه"]),
    ("deck.add_card", ["Add card", "Karte hinzufügen", "Añadir tarjeta", "Kart ekle", "افزودن کارت"]),
    ("deck.browse", ["Browse cards", "Karten ansehen", "Ver tarjetas", "Kartlara gözat", "مرور کارت‌ها"]),
    ("deck.continue", ["Continue", "Weiter", "Continuar", "Devam", "ادامه"]),
    ("deck.created", ["Deck “{}” created", "Deck „{}“ erstellt", "Mazo «{}» creado", "“{}” destesi oluşturuldu", "دسته ساخته شد: {}"]),
    ("deck.delete", ["Delete deck", "Deck löschen", "Eliminar mazo", "Desteyi sil", "حذف دسته"]),
    ("deck.delete_body", ["This also deletes its cards ({}) and gems. You can undo it right afterwards.", "Das löscht auch die Karten ({}) und Edelsteine. Direkt danach kannst du es rückgängig machen.", "También se eliminan sus tarjetas ({}) y gemas. Puedes deshacerlo justo después.", "Kartlar ({}) ve mücevherler de silinir. Hemen ardından geri alabilirsin.", "کارت‌ها ({}) و جواهرهای آن هم حذف می‌شوند. بلافاصله می‌توانید واگرد کنید."]),
    ("deck.delete_title", ["Delete “{}”?", "„{}“ löschen?", "¿Eliminar «{}»?", "“{}” silinsin mi?", "دسته {} حذف شود؟"]),
    ("deck.deleted", ["Deck “{}” deleted", "Deck „{}“ gelöscht", "Mazo «{}» eliminado", "“{}” destesi silindi", "دسته حذف شد: {}"]),
    ("deck.export_apkg", ["Export as Anki deck (.apkg)", "Als Anki-Deck exportieren (.apkg)", "Exportar como mazo de Anki (.apkg)", "Anki destesi olarak dışa aktar (.apkg)", "خروجی دسته Anki با پسوند apkg"]),
    ("deck.level", ["Level {}", "Stufe {}", "Nivel {}", "Seviye {}", "سطح {}"]),
    ("deck.meta", ["Cards: {} · Passed: {}", "Karten: {} · Gewusst: {}", "Tarjetas: {} · Sabidas: {}", "Kart: {} · Geçilen: {}", "کارت‌ها: {} · قبول‌شده: {}"]),
    ("deck.name", ["Deck name", "Deck-Name", "Nombre del mazo", "Deste adı", "نام دسته"]),
    ("deck.name_hint", ["Use :: for sub-decks, for example Languages::German", "Mit :: bildest du Unter-Decks, z. B. Sprachen::Deutsch", "Usa :: para subtemas, por ejemplo Idiomas::Alemán", "Alt desteler için :: kullan, ör. Diller::Almanca", "برای زیردسته از :: استفاده کنید، مثلاً زبان‌ها::آلمانی"]),
    ("deck.new_sub", ["New sub-deck", "Neues Unter-Deck", "Nuevo submazo", "Yeni alt deste", "زیردسته جدید"]),
    ("deck.clean", ["Clean up cards", "Karten aufräumen", "Limpiar tarjetas", "Kartları temizle", "پاک‌سازی کارت‌ها"]),
    ("clean.title", ["Clean up \"{}\"", "\"{}\" aufräumen", "Limpiar \"{}\"", "\"{}\" temizle", "پاک‌سازی «{}»"]),
    ("clean.all_decks", ["all decks", "alle Stapel", "todos los mazos", "tüm desteler", "همه دسته‌ها"]),
    ("clean.intro", ["Removes cards that only repeat another card, and repairs text that was decoded wrongly. You can undo it.", "Entfernt Karten, die nur eine andere Karte wiederholen, und repariert falsch dekodierten Text. Du kannst es rückgängig machen.", "Quita las tarjetas que solo repiten otra y repara el texto mal decodificado. Puedes deshacerlo.", "Başka bir kartı yalnızca tekrar eden kartları kaldırır ve yanlış çözülmüş metni onarır. Geri alabilirsin.", "کارت‌هایی که فقط تکرار کارت دیگری هستند را حذف می‌کند و متن نادرست را ترمیم می‌کند. می‌توانید آن را بازگردانید."]),
    ("clean.twins", ["{} reversed twin cards (the same note again, with term and meaning swapped)", "{} umgekehrte Zwillingskarten (dieselbe Notiz, Begriff und Bedeutung vertauscht)", "{} tarjetas gemelas invertidas (la misma nota con término y significado intercambiados)", "{} ters ikiz kart (aynı not, terim ve anlam yer değiştirmiş)", "{} کارت دوقلوی برعکس (همان یادداشت با جابه‌جایی واژه و معنی)"]),
    ("clean.duplicates", ["{} duplicate cards", "{} doppelte Karten", "{} tarjetas duplicadas", "{} yinelenen kart", "{} کارت تکراری"]),
    ("clean.repairs", ["{} cards with damaged text to repair", "{} Karten mit beschädigtem Text werden repariert", "{} tarjetas con texto dañado para reparar", "Onarılacak bozuk metinli {} kart", "{} کارت با متن آسیب‌دیده برای ترمیم"]),
    ("clean.nothing", ["Nothing to clean up here.", "Hier gibt es nichts aufzuräumen.", "No hay nada que limpiar aquí.", "Burada temizlenecek bir şey yok.", "اینجا چیزی برای پاک‌سازی نیست."]),
    ("clean.confirm", ["Clean up", "Aufräumen", "Limpiar", "Temizle", "پاک‌سازی"]),
    ("clean.done", ["Cleaned up {} cards.", "{} Karten aufgeräumt.", "Se limpiaron {} tarjetas.", "{} kart temizlendi.", "{} کارت پاک‌سازی شد."]),
    ("settings.clean", ["Clean up all decks", "Alle Stapel aufräumen", "Limpiar todos los mazos", "Tüm desteleri temizle", "پاک‌سازی همه دسته‌ها"]),
    ("deck.rename", ["Rename", "Umbenennen", "Renombrar", "Yeniden adlandır", "تغییر نام"]),
    ("deck.study", ["Study", "Lernen", "Estudiar", "Çalış", "مطالعه"]),
    ("deck.study_all", ["Study all cards", "Alle Karten lernen", "Estudiar todas las tarjetas", "Tüm kartları çalış", "مطالعه همه کارت‌ها"]),
    ("deck.study_open", ["Study cards not yet passed", "Noch nicht gewusste Karten lernen", "Estudiar las tarjetas pendientes", "Henüz geçilmeyen kartları çalış", "مطالعه کارت‌های قبول‌نشده"]),
    ("err.file_too_big", ["That file is too large.", "Diese Datei ist zu groß.", "Ese archivo es demasiado grande.", "Bu dosya çok büyük.", "این فایل بیش از حد بزرگ است."]),
    ("err.no_deck", ["Choose a deck first.", "Wähle zuerst ein Deck.", "Elige primero un mazo.", "Önce bir deste seç.", "ابتدا یک دسته انتخاب کنید."]),
    ("err.save", ["Couldn't save your data:", "Deine Daten konnten nicht gespeichert werden:", "No se pudieron guardar tus datos:", "Verilerin kaydedilemedi:", "ذخیره داده‌ها ممکن نشد:"]),
    ("err.sound_device", ["No audio output is available.", "Kein Audioausgang verfügbar.", "No hay salida de audio disponible.", "Ses çıkışı bulunamadı.", "خروجی صدا در دسترس نیست."]),
    ("err.sound_format", ["This sound format can't be played.", "Dieses Tonformat kann nicht abgespielt werden.", "Este formato de sonido no se puede reproducir.", "Bu ses biçimi oynatılamıyor.", "این قالب صدا قابل پخش نیست."]),
    ("err.sound_missing", ["The sound file is missing.", "Die Tondatei fehlt.", "Falta el archivo de sonido.", "Ses dosyası bulunamadı.", "فایل صدا پیدا نشد."]),
    ("export.done_apkg", ["Exported: {} cards, {} media files", "Exportiert: {} Karten, {} Mediendateien", "Exportado: {} tarjetas, {} archivos multimedia", "Dışa aktarıldı: {} kart, {} medya dosyası", "خروجی گرفته شد: {} کارت، {} فایل رسانه"]),
    ("export.missing_media", ["Missing media files: {}", "Fehlende Mediendateien: {}", "Archivos multimedia que faltan: {}", "Eksik medya dosyaları: {}", "فایل‌های رسانه‌ای گم‌شده: {}"]),
    ("export.working", ["Exporting…", "Exportiere …", "Exportando…", "Dışa aktarılıyor…", "در حال خروجی گرفتن…"]),
    ("extract.create", ["Create cards ({})", "Karten erstellen ({})", "Crear tarjetas ({})", "Kartları oluştur ({})", "ساخت {} کارت"]),
    ("extract.custom", ["Add a custom card", "Eigene Karte hinzufügen", "Añadir una tarjeta propia", "Özel kart ekle", "افزودن کارت دلخواه"]),
    ("extract.done", ["Cards created: {} in “{}”", "Erstellte Karten: {} in „{}“", "Tarjetas creadas: {} en «{}»", "Oluşturulan kartlar: {} (“{}” destesinde)", "کارت‌های ساخته‌شده: {} در {}"]),
    ("extract.exists", ["already in deck", "schon im Deck", "ya está en el mazo", "zaten destede", "از قبل در دسته هست"]),
    ("extract.found", ["Found: {}", "Gefunden: {}", "Encontradas: {}", "Bulunan: {}", "پیدا شده: {}"]),
    ("extract.headings", ["Headings", "Überschriften", "Encabezados", "Başlıklar", "سرتیترها"]),
    ("extract.headings_tip", ["Each heading becomes a term and the text under it the meaning", "Jede Überschrift wird zum Begriff, der Text darunter zur Bedeutung", "Cada encabezado es un término y el texto debajo, el significado", "Her başlık bir terim, altındaki metin anlam olur", "هر سرتیتر یک واژه و متن زیر آن معنی می‌شود"]),
    ("extract.into", ["Add to deck", "Zu Deck hinzufügen", "Añadir al mazo", "Şu desteye ekle", "افزودن به دسته"]),
    ("extract.intro", ["Funki looks for patterns in your note: term :: meaning, Q:/A:, **term**: meaning, ==blanks== and two-column tables.", "Funki sucht Muster in deiner Notiz: Begriff :: Bedeutung, Q:/A:, **Begriff**: Bedeutung, ==Lücken== und zweispaltige Tabellen.", "Funki busca patrones en tu nota: término :: significado, Q:/A:, **término**: significado, ==huecos== y tablas de dos columnas.", "Funki notunda şu kalıpları arar: terim :: anlam, Q:/A:, **terim**: anlam, ==boşluklar== ve iki sütunlu tablolar.", "فانکی الگوهای یادداشت شما را پیدا می‌کند: واژه :: معنی، Q:/A:، **واژه**: معنی، ==جای‌خالی== و جدول‌های دوستونه."]),
    ("extract.loose", ["Simple pairs", "Einfache Paare", "Pares simples", "Basit çiftler", "جفت‌های ساده"]),
    ("extract.loose_tip", ["Also treat lines like “term - meaning” as cards", "Auch Zeilen wie „Begriff - Bedeutung“ als Karten behandeln", "Tratar también líneas como «término - significado» como tarjetas", "“terim - anlam” gibi satırları da kart say", "خط‌هایی مثل «واژه - معنی» هم کارت شوند"]),
    ("extract.new_deck", ["…or a new deck name", "… oder ein neuer Deck-Name", "…o un nombre de mazo nuevo", "…veya yeni bir deste adı", "…یا نام یک دسته جدید"]),
    ("extract.none", ["No cards found. Try a pattern such as term :: meaning, or turn on headings.", "Keine Karten gefunden. Probiere ein Muster wie Begriff :: Bedeutung oder aktiviere Überschriften.", "No se encontraron tarjetas. Prueba un patrón como término :: significado o activa los encabezados.", "Kart bulunamadı. “terim :: anlam” gibi bir kalıp dene veya başlıkları aç.", "کارتی پیدا نشد. الگویی مثل واژه :: معنی را امتحان کنید یا سرتیترها را روشن کنید."]),
    ("extract.patterns", ["Patterns", "Muster", "Patrones", "Kalıplar", "الگوها"]),
    ("extract.patterns_tip", ["term :: meaning, Q:/A:, **term**: meaning, ==blank==, tables", "Begriff :: Bedeutung, Q:/A:, **Begriff**: Bedeutung, ==Lücke==, Tabellen", "término :: significado, Q:/A:, **término**: significado, ==hueco==, tablas", "terim :: anlam, Q:/A:, **terim**: anlam, ==boşluk==, tablolar", "واژه :: معنی، Q:/A:، **واژه**: معنی، ==جای‌خالی==، جدول"]),
    ("extract.title", ["Make flashcards from this note", "Karteikarten aus dieser Notiz erstellen", "Crear tarjetas desde esta nota", "Bu nottan kartlar oluştur", "ساخت فلش‌کارت از این یادداشت"]),
    ("fmt.blank", ["Fill-in-the-blank (==text==)", "Lückentext (==Text==)", "Rellenar el hueco (==texto==)", "Boşluk doldurma (==metin==)", "جای‌خالی (==متن==)"]),
    ("fmt.bold", ["Bold", "Fett", "Negrita", "Kalın", "پررنگ"]),
    ("fmt.code", ["Code", "Code", "Código", "Kod", "کد"]),
    ("fmt.heading", ["Heading", "Überschrift", "Encabezado", "Başlık", "سرتیتر"]),
    ("fmt.italic", ["Italic", "Kursiv", "Cursiva", "İtalik", "کج"]),
    ("fmt.list", ["Bullet list", "Aufzählung", "Lista con viñetas", "Madde listesi", "فهرست نقطه‌ای"]),
    ("fmt.pair", ["Term :: meaning", "Begriff :: Bedeutung", "Término :: significado", "Terim :: anlam", "واژه :: معنی"]),
    ("fmt.quote", ["Quote", "Zitat", "Cita", "Alıntı", "نقل‌قول"]),
    ("fmt.todo", ["Checklist", "Checkliste", "Lista de tareas", "Yapılacaklar", "فهرست کارها"]),
    ("home.drop_hint", ["You can also drop an .apkg file onto this window.", "Du kannst auch eine .apkg-Datei auf dieses Fenster ziehen.", "También puedes soltar un archivo .apkg en esta ventana.", "Bir .apkg dosyasını bu pencereye de bırakabilirsin.", "می‌توانید فایل apkg را روی این پنجره رها کنید."]),
    ("home.empty_body", ["Create a deck, or import an Anki deck (.apkg) or a CSV file.", "Erstelle ein Deck oder importiere ein Anki-Deck (.apkg) bzw. eine CSV-Datei.", "Crea un mazo o importa un mazo de Anki (.apkg) o un archivo CSV.", "Bir deste oluştur ya da Anki destesi (.apkg) veya CSV dosyası içe aktar.", "یک دسته بسازید یا دسته Anki با پسوند apkg یا فایل CSV وارد کنید."]),
    ("home.empty_title", ["Your flashcards start here", "Hier beginnen deine Karteikarten", "Tus tarjetas empiezan aquí", "Kartların burada başlıyor", "فلش‌کارت‌های شما از اینجا شروع می‌شود"]),
    ("home.import", ["Import", "Importieren", "Importar", "İçe aktar", "وارد کردن"]),
    ("home.new_deck", ["New deck", "Neues Deck", "Nuevo mazo", "Yeni deste", "دسته جدید"]),
    ("home.subtitle", ["Decks: {} · Cards: {}", "Decks: {} · Karten: {}", "Mazos: {} · Tarjetas: {}", "Deste: {} · Kart: {}", "دسته‌ها: {} · کارت‌ها: {}"]),
    ("home.today", ["Today: {}", "Heute: {}", "Hoy: {}", "Bugün: {}", "امروز: {}"]),
    ("import.done", ["Import finished", "Import abgeschlossen", "Importación terminada", "İçe aktarma bitti", "وارد کردن پایان یافت"]),
    ("import.failed", ["Import failed", "Import fehlgeschlagen", "Error al importar", "İçe aktarma başarısız", "وارد کردن ناموفق بود"]),
    ("import.skipped_rows", ["Rows skipped (empty term or meaning): {}", "Übersprungene Zeilen (leerer Begriff oder leere Bedeutung): {}", "Filas omitidas (término o significado vacío): {}", "Atlanan satırlar (boş terim veya anlam): {}", "ردیف‌های ردشده (واژه یا معنی خالی): {}"]),
    ("import.summary", ["Added: {} · Updated: {} · Unchanged: {}", "Hinzugefügt: {} · Aktualisiert: {} · Unverändert: {}", "Añadidas: {} · Actualizadas: {} · Sin cambios: {}", "Eklenen: {} · Güncellenen: {} · Değişmeyen: {}", "افزوده‌شده: {} · به‌روزشده: {} · بدون تغییر: {}"]),
    ("import.working", ["Importing…", "Importiere …", "Importando…", "İçe aktarılıyor…", "در حال وارد کردن…"]),
    ("media.missing", ["Picture or sound not found", "Bild oder Ton nicht gefunden", "No se encontró la imagen o el sonido", "Resim veya ses bulunamadı", "تصویر یا صدا پیدا نشد"]),
    ("media.online", ["Online pictures aren't loaded", "Online-Bilder werden nicht geladen", "Las imágenes en línea no se cargan", "Çevrimiçi resimler yüklenmez", "تصاویر آنلاین بارگذاری نمی‌شوند"]),
    ("media.unsupported", ["This picture format isn't supported", "Dieses Bildformat wird nicht unterstützt", "Este formato de imagen no es compatible", "Bu resim biçimi desteklenmiyor", "این قالب تصویر پشتیبانی نمی‌شود"]),
    ("nav.cards", ["Flashcards", "Karteikarten", "Tarjetas", "Kartlar", "فلش‌کارت"]),
    ("nav.create", ["Create", "Erstellen", "Crear", "Oluştur", "ساخت"]),
    ("create.notes", ["Create Notes", "Notizen erstellen", "Crear notas", "Not oluştur", "ساخت یادداشت"]),
    ("create.cards", ["Create Flashcards", "Karteikarten erstellen", "Crear tarjetas", "Bilgi kartı oluştur", "ساخت فلش‌کارت"]),
    ("create.notes_short", ["Notes", "Notizen", "Notas", "Notlar", "یادداشت"]),
    ("create.cards_short", ["Cards", "Karten", "Tarjetas", "Kartlar", "کارت‌ها"]),
    ("create.mine", ["Cards you added", "Von dir hinzugefügte Karten", "Tarjetas que añadiste", "Eklediğin kartlar", "کارت‌هایی که افزوده‌ای"]),
    ("create.mine_none", ["Cards you add here are listed so you can delete them again.", "Karten, die du hier hinzufügst, erscheinen hier und können wieder gelöscht werden.", "Las tarjetas que añadas aquí aparecen en esta lista para poder borrarlas.", "Buradan eklediğin kartlar burada listelenir, böylece tekrar silebilirsin.", "کارت‌هایی که اینجا اضافه می‌کنی در این فهرست می‌آیند تا بتوانی دوباره حذفشان کنی."]),
    ("create.delete_mine", ["Delete all {} of my cards", "Alle {} meiner Karten löschen", "Borrar mis {} tarjetas", "{} kartımın hepsini sil", "حذف همه {} کارت من"]),
    ("create.deck", ["Deck", "Stapel", "Mazo", "Deste", "دسته"]),
    ("create.new_deck_hint", ["Or type a new deck name", "Oder neuen Stapelnamen eingeben", "O escribe un nombre de mazo nuevo", "Ya da yeni deste adı yaz", "یا نام دسته‌ی جدید را بنویس"]),
    ("create.add_card", ["Add card", "Karte hinzufügen", "Añadir tarjeta", "Kart ekle", "افزودن کارت"]),
    ("create.add_hint", ["Ctrl+Enter adds the card and keeps the deck selected.", "Strg+Enter fügt die Karte hinzu und behält den Stapel.", "Ctrl+Intro añade la tarjeta y mantiene el mazo.", "Ctrl+Enter kartı ekler ve desteyi korur.", "Ctrl+Enter کارت را اضافه می‌کند و دسته را نگه می‌دارد."]),
    ("create.exists", ["This term is already in the deck", "Dieser Begriff ist schon im Stapel", "Este término ya está en el mazo", "Bu terim destede zaten var", "این واژه از قبل در دسته هست"]),
    ("create.added", ["Added to {}", "Zu {} hinzugefügt", "Añadida a {}", "{} destesine eklendi", "به {} اضافه شد"]),
    ("create.need_both", ["Write both a term and a meaning.", "Schreibe Begriff und Bedeutung.", "Escribe el término y el significado.", "Terim ve anlamı yaz.", "هم واژه و هم معنی را بنویس."]),
    ("create.bulk", ["Add many at once", "Viele auf einmal hinzufügen", "Añadir muchas a la vez", "Birden çok ekle", "افزودن گروهی"]),
    ("create.bulk_help", ["One card per line: term - meaning, term: meaning, term ; meaning, or a tab between them.", "Eine Karte pro Zeile: Begriff - Bedeutung, Begriff: Bedeutung, Begriff ; Bedeutung oder ein Tab dazwischen.", "Una tarjeta por línea: término - significado, término: significado, término ; significado, o una tabulación entre ambos.", "Satır başına bir kart: terim - anlam, terim: anlam, terim ; anlam ya da aralarında sekme.", "هر خط یک کارت: واژه - معنی، واژه: معنی، واژه ; معنی، یا یک تب میان آن‌ها."]),
    ("create.bulk_count", ["{} cards found", "{} Karten gefunden", "{} tarjetas encontradas", "{} kart bulundu", "{} کارت پیدا شد"]),
    ("create.bulk_skipped", ["{} lines without a meaning are skipped", "{} Zeilen ohne Bedeutung werden übersprungen", "Se omiten {} líneas sin significado", "Anlamı olmayan {} satır atlanır", "{} خط بدون معنی نادیده گرفته می‌شود"]),
    ("create.bulk_add", ["Add {} cards", "{} Karten hinzufügen", "Añadir {} tarjetas", "{} kart ekle", "افزودن {} کارت"]),
    ("create.practise", ["Practise this deck", "Diesen Stapel üben", "Practicar este mazo", "Bu desteyi çalış", "تمرین این دسته"]),
    ("create.no_decks", ["Type a name below to start your first deck.", "Gib unten einen Namen ein, um deinen ersten Stapel zu beginnen.", "Escribe un nombre abajo para empezar tu primer mazo.", "İlk destene başlamak için aşağıya bir ad yaz.", "برای شروع اولین دسته، پایین یک نام بنویس."]),
    ("create.conv_done", ["Created {} cards in {}.", "{} Karten in {} erstellt.", "Se crearon {} tarjetas en {}.", "{} kart {} destesinde oluşturuldu.", "{} کارت در {} ساخته شد."]),
    ("nav.notes", ["Notes", "Notizen", "Notas", "Notlar", "یادداشت‌ها"]),
    ("nav.settings", ["Settings", "Einstellungen", "Ajustes", "Ayarlar", "تنظیمات"]),
    ("nav.stats", ["Statistics", "Statistik", "Estadísticas", "İstatistik", "آمار"]),
    ("notes.library", ["Library", "Bibliothek", "Biblioteca", "Kitaplık", "کتابخانه"]),
    ("notes.all_notes", ["All notes", "Alle Notizen", "Todas las notas", "Tüm notlar", "همه یادداشت\u{200c}ها"]),
    ("notes.pinned", ["Pinned", "Angeheftet", "Fijadas", "Sabitlenenler", "سنجاق\u{200c}شده"]),
    ("notes.recent", ["Recent", "Zuletzt", "Recientes", "Son", "اخیر"]),
    ("notes.folders", ["Folders", "Ordner", "Carpetas", "Klasörler", "پوشه\u{200c}ها"]),
    ("notes.sort_modified", ["Last edited", "Zuletzt bearbeitet", "Última edición", "Son düzenleme", "آخرین ویرایش"]),
    ("notes.sort_created", ["Newest", "Neueste", "Más nuevas", "En yeni", "جدیدترین"]),
    ("notes.sort_title", ["Title A–Z", "Titel A–Z", "Título A–Z", "Başlık A–Z", "عنوان الف–ی"]),
    ("notes.grid", ["Cards", "Karten", "Tarjetas", "Kartlar", "کارت\u{200c}ها"]),
    ("notes.list", ["List", "Liste", "Lista", "Liste", "فهرست"]),
    ("notes.count", ["{} notes", "{} Notizen", "{} notas", "{} not", "{} یادداشت"]),
    ("notes.words", ["{} words", "{} Wörter", "{} palabras", "{} kelime", "{} کلمه"]),
    ("notes.edited", ["Edited {}", "Bearbeitet {}", "Editada {}", "Düzenlendi {}", "ویرایش {}"]),
    ("notes.saved", ["Saved", "Gespeichert", "Guardado", "Kaydedildi", "ذخیره شد"]),
    ("notes.write", ["Write", "Schreiben", "Escribir", "Yaz", "نوشتن"]),
    ("notes.no_folder", ["No folder", "Kein Ordner", "Sin carpeta", "Klasör yok", "بدون پوشه"]),
    ("notes.new_folder", ["New folder…", "Neuer Ordner…", "Nueva carpeta…", "Yeni klasör…", "پوشه جدید…"]),
    ("notes.empty_cta", ["Write your first note", "Schreibe deine erste Notiz", "Escribe tu primera nota", "İlk notunu yaz", "اولین یادداشت خود را بنویسید"]),
    ("notes.empty_search", ["No notes match your search.", "Keine Notiz passt zur Suche.", "Ninguna nota coincide con la búsqueda.", "Aramanla eşleşen not yok.", "یادداشتی با جستجوی شما مطابقت ندارد."]),
    ("notes.pinned_empty", ["Pin notes to keep them here.", "Hefte Notizen an, um sie hier zu behalten.", "Fija notas para tenerlas aquí.", "Notları buraya sabitle.", "یادداشت\u{200c}ها را سنجاق کنید تا اینجا بمانند."]),
    ("notes.recent_empty", ["Nothing edited in the last 7 days.", "In den letzten 7 Tagen nichts bearbeitet.", "Nada editado en los últimos 7 días.", "Son 7 günde düzenleme yok.", "در ۷ روز گذشته چیزی ویرایش نشده است."]),
    ("notes.today", ["Today", "Heute", "Hoy", "Bugün", "امروز"]),
    ("notes.yesterday", ["Yesterday", "Gestern", "Ayer", "Dün", "دیروز"]),
    ("notes.open", ["Open", "Öffnen", "Abrir", "Aç", "باز کردن"]),
    ("notes.unpin", ["Unpin", "Lösen", "Desfijar", "Sabitlemeyi kaldır", "برداشتن سنجاق"]),
    ("notes.body_hint", ["Write your note… Markdown works.", "Schreibe deine Notiz … Markdown funktioniert.", "Escribe tu nota… Markdown funciona.", "Notunu yaz… Markdown çalışır.", "یادداشت خود را بنویسید… مارک‌داون پشتیبانی می‌شود."]),
    ("notes.card_from_selection", ["Make a card from the selected text", "Karte aus markiertem Text erstellen", "Crear tarjeta con el texto seleccionado", "Seçili metinden kart oluştur", "ساخت کارت از متن انتخاب‌شده"]),
    ("notes.delete_forever", ["Delete forever", "Endgültig löschen", "Eliminar para siempre", "Kalıcı olarak sil", "حذف همیشگی"]),
    ("notes.make_cards", ["Make flashcards", "Karteikarten erstellen", "Crear tarjetas", "Kart oluştur", "ساخت فلش‌کارت"]),
    ("notes.new", ["New note", "Neue Notiz", "Nueva nota", "Yeni not", "یادداشت جدید"]),
    ("notes.pin", ["Pin", "Anheften", "Fijar", "Sabitle", "سنجاق"]),
    ("notes.preview", ["Preview", "Vorschau", "Vista previa", "Önizleme", "پیش‌نمایش"]),
    ("notes.preview_empty", ["Nothing to preview yet.", "Noch nichts zur Vorschau.", "Aún no hay nada que previsualizar.", "Önizlenecek bir şey yok.", "هنوز چیزی برای پیش‌نمایش نیست."]),
    ("notes.restore", ["Restore", "Wiederherstellen", "Restaurar", "Geri yükle", "بازیابی"]),
    ("notes.restored", ["Note restored", "Notiz wiederhergestellt", "Nota restaurada", "Not geri yüklendi", "یادداشت بازیابی شد"]),
    ("notes.search", ["Search notes", "Notizen durchsuchen", "Buscar notas", "Notlarda ara", "جست‌وجو در یادداشت‌ها"]),
    ("notes.split", ["Split", "Geteilt", "Dividida", "Bölünmüş", "دوبخشی"]),
    ("notes.title_hint", ["Title", "Titel", "Título", "Başlık", "عنوان"]),
    ("notes.to_trash", ["Move to trash", "In den Papierkorb", "Mover a la papelera", "Çöp kutusuna taşı", "انتقال به سطل زباله"]),
    ("notes.trash", ["Trash", "Papierkorb", "Papelera", "Çöp kutusu", "سطل زباله"]),
    ("notes.trash_empty", ["The trash is empty.", "Der Papierkorb ist leer.", "La papelera está vacía.", "Çöp kutusu boş.", "سطل زباله خالی است."]),
    ("notes.trashed", ["Moved to trash", "In den Papierkorb verschoben", "Movida a la papelera", "Çöp kutusuna taşındı", "به سطل زباله منتقل شد"]),
    ("settings.about", ["About", "Über Funki", "Acerca de", "Hakkında", "درباره"]),
    ("settings.appearance", ["Appearance", "Darstellung", "Apariencia", "Görünüm", "ظاهر"]),
    ("settings.hide_echo", ["Hide the front when a card repeats it on the back", "Vorderseite ausblenden, wenn die Rückseite sie wiederholt", "Ocultar el anverso cuando el reverso lo repite", "Arka yüz ön yüzü tekrar ediyorsa gizle", "پنهان کردن روی کارت وقتی پشت کارت آن را تکرار می‌کند"]),
    ("settings.autoplay", ["Play sounds automatically", "Töne automatisch abspielen", "Reproducir sonidos automáticamente", "Sesleri otomatik oynat", "پخش خودکار صداها"]),
    ("settings.colors", ["Colour theme", "Farbthema", "Tema de color", "Renk teması", "رنگ‌بندی"]),
    ("settings.dark", ["Dark", "Dunkel", "Oscuro", "Koyu", "تیره"]),
    ("settings.data", ["Your data", "Deine Daten", "Tus datos", "Verilerin", "داده‌های شما"]),
    ("settings.data_hint", ["Everything is stored in this folder. Copy it to back up or move your library.", "Alles liegt in diesem Ordner. Kopiere ihn, um deine Bibliothek zu sichern oder umzuziehen.", "Todo se guarda en esta carpeta. Cópiala para hacer una copia de seguridad o mover tu biblioteca.", "Her şey bu klasörde saklanır. Yedeklemek veya taşımak için klasörü kopyala.", "همه‌چیز در این پوشه ذخیره می‌شود. برای پشتیبان‌گیری یا انتقال کتابخانه، آن را کپی کنید."]),
    ("settings.repeat_gap", ["A repeated card comes back after", "Eine wiederholte Karte kommt zurück nach", "Una tarjeta repetida vuelve después de", "Tekrarlanan kart şundan sonra geri gelir:", "کارت تکرارشده بعد از این تعداد برمی‌گردد:"]),
    ("settings.repeat_unit", ["other cards", "anderen Karten", "otras tarjetas", "başka kart", "کارت دیگر"]),
    ("settings.repeat_hint", ["Between 3 and 10. It comes back again and again, after that many different cards, until you pass it.", "Zwischen 3 und 10. Sie kommt immer wieder nach so vielen verschiedenen Karten zurück, bis du sie bestehst.", "Entre 3 y 10. Vuelve una y otra vez, tras esa cantidad de tarjetas distintas, hasta que la pases.", "3 ile 10 arasında. Sen geçene kadar, o kadar farklı karttan sonra tekrar tekrar gelir.", "بین ۳ تا ۱۰. تا وقتی ردش نکنی، پس از همین تعداد کارت متفاوت دوباره می‌آید."]),
    ("settings.graphics", ["Graphics", "Grafik", "Gráficos", "Grafik", "گرافیک"]),
    ("settings.graphics_hint", ["How the window is drawn. If the window flickers while you drag its edge, or does not open, try another mode. Funki falls back by itself if a mode does not start.", "Wie das Fenster gezeichnet wird. Flackert das Fenster beim Ziehen am Rand oder öffnet es sich nicht, probiere einen anderen Modus. Funki weicht selbst aus, wenn ein Modus nicht startet.", "Cómo se dibuja la ventana. Si parpadea al arrastrar el borde, o no se abre, prueba otro modo. Funki vuelve solo a otro modo si uno no arranca.", "Pencerenin nasıl çizileceği. Kenarını sürüklerken titriyorsa veya açılmıyorsa başka bir mod dene. Bir mod başlamazsa Funki kendiliğinden başkasına geçer.", "نحوه رسم پنجره. اگر هنگام کشیدن لبه پنجره سوسو می‌زند یا باز نمی‌شود، حالت دیگری را امتحان کنید. اگر حالتی شروع نشود، فانکی خودش حالت دیگری را امتحان می‌کند."]),
    ("settings.graphics_now", ["In use now: {}", "Gerade in Benutzung: {}", "En uso ahora: {}", "Şu an kullanılan: {}", "اکنون در حال استفاده: {}"]),
    ("settings.graphics_restart", ["Restart Funki to use the new mode.", "Starte Funki neu, um den neuen Modus zu nutzen.", "Reinicia Funki para usar el nuevo modo.", "Yeni modu kullanmak için Funki'yi yeniden başlat.", "برای استفاده از حالت جدید، فانکی را دوباره راه‌اندازی کنید."]),
    ("settings.sound", ["Sound", "Ton", "Sonido", "Ses", "صدا"]),
    ("settings.sfx", ["Sound effects", "Soundeffekte", "Efectos de sonido", "Ses efektleri", "افکت‌های صوتی"]),
    ("settings.sfx_hint", ["Short sounds when you learn a card, repeat one, reach a milestone, finish a round or deck, and finish a test. They never cut off a word being read aloud.", "Kurze Töne beim Lernen oder Wiederholen einer Karte, bei Meilensteinen, am Ende einer Runde, eines Stapels und eines Tests. Sie unterbrechen nie ein vorgelesenes Wort.", "Sonidos breves al aprender o repetir una tarjeta, al alcanzar un hito y al terminar una ronda, un mazo o una prueba. Nunca interrumpen una palabra leída en voz alta.", "Bir kartı öğrenince, tekrarlayınca, bir kilometre taşına ulaşınca, tur, deste veya test bitince kısa sesler. Sesli okunan bir kelimeyi asla kesmezler.", "صداهای کوتاه هنگام یادگرفتن یا تکرار کارت، رسیدن به هر مرحله، پایان دور، دسته یا آزمون. هرگز وسط خواندن یک واژه نمی‌پرند."]),
    ("settings.sfx_volume", ["Volume", "Lautstärke", "Volumen", "Ses düzeyi", "بلندی صدا"]),
    ("settings.sfx_test", ["Play a sample", "Beispiel abspielen", "Reproducir una muestra", "Örnek çal", "پخش نمونه"]),
    ("settings.keys", ["While studying: Space or Tab = flip · ←/1 = Repeat · →/2 = Pass · Z or Backspace = Undo · E = Edit · Esc = Exit · F11 = Full screen", "Beim Lernen: Leertaste oder Tab = umdrehen · ←/1 = Wiederholen · →/2 = Gewusst · Z oder Rücktaste = Rückgängig · E = Bearbeiten · Esc = Beenden · F11 = Vollbild", "Al estudiar: Espacio o Tab = girar · ←/1 = Repetir · →/2 = Lo sé · Z o Retroceso = Deshacer · E = Editar · Esc = Salir · F11 = Pantalla completa", "Çalışırken: Boşluk veya Tab = çevir · ←/1 = Tekrarla · →/2 = Biliyorum · Z veya Geri tuşu = Geri al · E = Düzenle · Esc = Çık · F11 = Tam ekran", "هنگام مطالعه: فاصله یا Tab = برگرداندن · →/1 = تکرار · ←/2 = بلدم · Z یا Backspace = واگرد · E = ویرایش · Esc = خروج · F11 = تمام‌صفحه"]),
    ("settings.keys_app", ["Everywhere else: Tab / Shift+Tab = next / previous tab · Backspace = back · Page Up / Page Down / Home / End = scroll. In a test: 1–4 = choose · Enter or Tab = next · Backspace = previous. (Not while typing in a text box.)", "Überall sonst: Tab / Umschalt+Tab = nächster / vorheriger Reiter · Rücktaste = zurück · Bild auf/ab, Pos1, Ende = scrollen. Im Test: 1–4 = wählen · Enter oder Tab = weiter · Rücktaste = zurück. (Nicht beim Tippen in einem Textfeld.)", "En el resto: Tab / Mayús+Tab = pestaña siguiente / anterior · Retroceso = atrás · Re Pág / Av Pág / Inicio / Fin = desplazar. En una prueba: 1–4 = elegir · Enter o Tab = siguiente · Retroceso = anterior. (No mientras escribes en un cuadro de texto.)", "Diğer her yerde: Tab / Shift+Tab = sonraki / önceki sekme · Geri tuşu = geri · Page Up / Page Down / Home / End = kaydır. Testte: 1–4 = seç · Enter veya Tab = ileri · Geri tuşu = önceki. (Bir metin kutusuna yazarken değil.)", "همه‌جای دیگر: Tab / Shift+Tab = زبانه بعدی / قبلی · Backspace = بازگشت · Page Up / Page Down / Home / End = پیمایش. در آزمون: ۱–۴ = انتخاب · Enter یا Tab = بعدی · Backspace = قبلی. (هنگام تایپ در کادر متن نه.)"]),
    ("settings.language", ["Language", "Sprache", "Idioma", "Dil", "زبان"]),
    ("settings.language_hint", ["Applies immediately.", "Gilt sofort.", "Se aplica de inmediato.", "Hemen uygulanır.", "بلافاصله اعمال می‌شود."]),
    ("settings.licenses", ["Fonts: {} (open licences).", "Schriften: {} (offene Lizenzen).", "Fuentes: {} (licencias abiertas).", "Yazı tipleri: {} (açık lisanslar).", "قلم‌ها: {} — مجوزهای آزاد."]),
    ("settings.light", ["Light", "Hell", "Claro", "Açık", "روشن"]),
    ("settings.open_folder", ["Open folder", "Ordner öffnen", "Abrir carpeta", "Klasörü aç", "باز کردن پوشه"]),
    ("settings.reduce_motion", ["Reduce motion (no animations)", "Weniger Bewegung (keine Animationen)", "Reducir movimiento (sin animaciones)", "Hareketi azalt (animasyon yok)", "کاهش حرکت — بدون انیمیشن"]),
    ("settings.shuffle", ["Shuffle cards when studying", "Karten beim Lernen mischen", "Mezclar las tarjetas al estudiar", "Çalışırken kartları karıştır", "درهم‌ریختن کارت‌ها هنگام مطالعه"]),
    ("settings.size", ["Interface size", "Größe der Oberfläche", "Tamaño de la interfaz", "Arayüz boyutu", "اندازه رابط"]),
    ("settings.study", ["Studying", "Lernen", "Estudio", "Çalışma", "مطالعه"]),
    ("settings.system", ["System default", "Systemstandard", "Predeterminado del sistema", "Sistem varsayılanı", "پیش‌فرض سیستم"]),
    ("settings.tagline", ["Flashcards and notes. Opens and shares Anki decks.", "Karteikarten und Notizen. Öffnet und teilt Anki-Decks.", "Tarjetas y notas. Abre y comparte mazos de Anki.", "Kartlar ve notlar. Anki destelerini açar ve paylaşır.", "فلش‌کارت و یادداشت. دسته‌های Anki را باز و به‌اشتراک می‌گذارد."]),
    ("settings.theme", ["Theme", "Design", "Tema", "Tema", "پوسته"]),
    ("side.gems", ["Gems: {}", "Edelsteine: {}", "Gemas: {}", "Mücevher: {}", "جواهر: {}"]),
    ("side.streak", ["Streak: {}", "Serie: {}", "Racha: {}", "Seri: {}", "پیاپی: {}"]),
    ("stats.activity", ["Activity", "Aktivität", "Actividad", "Etkinlik", "فعالیت"]),
    ("stats.best", ["Best: {}", "Rekord: {}", "Mejor: {}", "En iyi: {}", "بهترین: {}"]),
    ("stats.cards", ["Cards", "Karten", "Tarjetas", "Kartlar", "کارت‌ها"]),
    ("stats.days", ["{} days", "{} Tage", "{} días", "{} gün", "{} روز"]),
    ("stats.decks", ["Decks", "Decks", "Mazos", "Desteler", "دسته‌ها"]),
    ("stats.empty", ["Study a few cards and your statistics will appear here.", "Lerne ein paar Karten, dann erscheint hier deine Statistik.", "Estudia unas tarjetas y tus estadísticas aparecerán aquí.", "Birkaç kart çalış, istatistiklerin burada görünsün.", "چند کارت مطالعه کنید تا آمارتان اینجا نمایش داده شود."]),
    ("stats.gems", ["Gems", "Edelsteine", "Gemas", "Mücevherler", "جواهرها"]),
    ("stats.hard", ["Trouble spots", "Problemkarten", "Puntos difíciles", "Zorlandıkların", "کارت‌های دشوار"]),
    ("stats.hard_hint", ["Cards you pressed Repeat on most often.", "Karten, bei denen du am häufigsten „Wiederholen“ gedrückt hast.", "Las tarjetas en las que más veces pulsaste Repetir.", "En sık “Tekrarla” dediğin kartlar.", "کارت‌هایی که بیشتر از همه «تکرار» را زده‌اید."]),
    ("stats.no_decks", ["No decks yet.", "Noch keine Decks.", "Aún no hay mazos.", "Henüz deste yok.", "هنوز دسته‌ای نیست."]),
    ("stats.passed", ["Passed", "Gewusst", "Sabidas", "Geçilen", "قبول‌شده"]),
    ("stats.rate", ["Pass rate", "Erfolgsquote", "Tasa de aciertos", "Başarı oranı", "نرخ موفقیت"]),
    ("stats.repeats", ["Repeat presses", "Wiederholen-Klicks", "Veces que pulsaste Repetir", "Tekrarla sayısı", "تعداد تکرار"]),
    ("stats.streak", ["Day streak", "Tage in Folge", "Días seguidos", "Gün serisi", "روزهای پیاپی"]),
    ("stats.time", ["Study time", "Lernzeit", "Tiempo de estudio", "Çalışma süresi", "زمان مطالعه"]),
    ("stats.tip_passed", ["Passed: {}", "Gewusst: {}", "Sabidas: {}", "Geçilen: {}", "قبول: {}"]),
    ("stats.tip_repeats", ["Repeat: {}", "Wiederholen: {}", "Repetir: {}", "Tekrarla: {}", "تکرار: {}"]),
    ("stats.today", ["Answered today", "Heute beantwortet", "Respondidas hoy", "Bugün cevaplanan", "پاسخ‌های امروز"]),
    ("study.again_badge", ["Again", "Nochmal", "Otra vez", "Yine", "دوباره"]),
    ("study.done_title", ["Session complete", "Lerneinheit abgeschlossen", "Sesión completada", "Oturum tamamlandı", "جلسه تمام شد"]),
    ("study.exit", ["Exit (Esc)", "Beenden (Esc)", "Salir (Esc)", "Çık (Esc)", "خروج با Esc"]),
    ("study.flip_hint", ["Click the card to flip it", "Klicke auf die Karte, um sie umzudrehen", "Haz clic en la tarjeta para girarla", "Çevirmek için karta tıkla", "برای برگرداندن، روی کارت کلیک کنید"]),
    ("study.hint", ["Repeat brings a card back after {} more cards", "„Wiederholen“ bringt die Karte nach {} weiteren Karten zurück", "Repetir devuelve la tarjeta tras {} tarjetas más", "“Tekrarla” kartı {} kart sonra geri getirir", "«تکرار» کارت را پس از {} کارت دیگر برمی‌گرداند"]),
    ("study.jar_to_go", ["Gems until the next level: {}", "Edelsteine bis zur nächsten Stufe: {}", "Gemas para el siguiente nivel: {}", "Sonraki seviyeye kalan mücevher: {}", "جواهر تا سطح بعد: {}"]),
    ("study.meaning", ["Meaning", "Bedeutung", "Significado", "Anlam", "معنی"]),
    ("study.nothing", ["There are no cards to study here.", "Hier gibt es keine Karten zum Lernen.", "No hay tarjetas para estudiar aquí.", "Burada çalışılacak kart yok.", "کارتی برای مطالعه اینجا نیست."]),
    ("study.pass", ["Pass", "Gewusst", "Lo sé", "Biliyorum", "بلدم"]),
    ("study.play", ["Play", "Abspielen", "Reproducir", "Oynat", "پخش"]),
    ("study.repeat", ["Repeat", "Wiederholen", "Repetir", "Tekrarla", "تکرار"]),
    ("study.repeating", ["Repeating: {}", "Wiederholungen: {}", "Repitiendo: {}", "Tekrarlanan: {}", "در حال تکرار: {}"]),
    ("study.stat_gems", ["Gems earned: {}", "Verdiente Edelsteine: {}", "Gemas ganadas: {}", "Kazanılan mücevher: {}", "جواهر کسب‌شده: {}"]),
    ("study.stat_passed", ["Passed: {}", "Gewusst: {}", "Sabidas: {}", "Geçilen: {}", "قبول: {}"]),
    ("study.stat_repeats", ["Repeats: {}", "Wiederholt: {}", "Repeticiones: {}", "Tekrar: {}", "تکرار: {}"]),
    ("study.term", ["Term", "Begriff", "Término", "Terim", "واژه"]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn table_is_complete_and_consistent() {
        let mut seen = HashSet::new();
        for (key, row) in TABLE {
            assert!(seen.insert(*key), "duplicate key {key}");
            let markers = row[0].matches("{}").count();
            for (lang, text) in ["en", "de", "es", "tr", "fa"].iter().zip(row) {
                assert!(!text.trim().is_empty(), "{key} has no {lang} text");
                assert_eq!(text.matches("{}").count(), markers, "{key} ({lang}) has a different number of {{}} markers");
            }
        }
    }

    #[test]
    fn every_key_used_in_the_code_exists() {
        let known: HashSet<&str> = TABLE.iter().map(|r| r.0).collect();
        let mut used = HashSet::new();
        for entry in std::fs::read_dir("src/ui").expect("src/ui") {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("i18n.rs") || path.ends_with("icons.rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("read");
            for part in source.split('"').skip(1).step_by(2) {
                let looks_like_key = part.contains('.')
                    && part.split('.').count() == 2
                    && part.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
                let is_file = [".rs", ".png", ".ttf", ".wav", ".ogg", ".mp3"].iter().any(|e| part.ends_with(e));
                if looks_like_key && !is_file {
                    used.insert(part.to_owned());
                }
            }
        }
        let missing: Vec<_> = used.iter().filter(|k| !known.contains(k.as_str())).collect();
        assert!(missing.is_empty(), "keys without translations: {missing:?}");
        let unused: Vec<_> = known.iter().filter(|k| !used.contains(**k)).collect();
        assert!(unused.is_empty(), "translations nobody uses: {unused:?}");
    }

    #[test]
    fn placeholders_are_filled_in_order() {
        set_language(Language::German);
        assert_eq!(tf("home.subtitle", &[&3, &120]), "Decks: 3 · Karten: 120");
        set_language(Language::Persian);
        assert!(tf("deck.created", &[&"x"]).contains('x'));
        set_language(Language::English);
        assert_eq!(t("act.save"), "Save");
    }
}
