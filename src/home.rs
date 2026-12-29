//! Shared launch window. Editors own document creation, recovery and file parsing.
use super::*;
use gtk::{
    Box as Row, Button, Label,
    Orientation::{Horizontal, Vertical},
};
use std::fs;

fn recent_path(app: &str) -> PathBuf {
    cfg().join(format!("recent-{app}.json"))
}
fn recent(app: &str) -> Vec<PathBuf> {
    fs::read(recent_path(app))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub fn remember(app: &str, path: &Path) {
    let mut list = recent(app);
    list.retain(|p| p != path);
    list.insert(0, path.into());
    list.truncate(12);
    if let Ok(bytes) = serde_json::to_vec(&list) {
        let _ = save(&recent_path(app), &bytes);
    }
}
pub fn enabled() -> bool {
    !cfg().join("skip-home").exists()
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Print {
    printer: String,
    grayscale: bool,
    duplex: bool,
}
fn print() -> Print {
    fs::read(cfg().join("print.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
#[allow(deprecated)]
pub fn prepare_print(op: &gtk::PrintOperation) {
    let p = print();
    let settings = gtk::PrintSettings::new();
    if !p.printer.is_empty() {
        settings.set_printer(&p.printer)
    }
    if p.grayscale {
        settings.set_use_color(false)
    }
    if p.duplex {
        settings.set_duplex(gtk::PrintDuplex::Vertical)
    }
    op.set_print_settings(Some(&settings))
}
fn label(s: &str, class: &str) -> Label {
    let l = Label::builder().label(tr(s)).xalign(0.).wrap(true).build();
    l.add_css_class(class);
    l
}
fn button(icon: &str, s: &str) -> Button {
    let row = Row::new(Horizontal, 10);
    row.append(&gtk::Image::from_icon_name(icon));
    row.append(&label(s, "heading"));
    Button::builder().child(&row).build()
}
fn action(row: &Row, s: &str, f: impl Fn() -> Res<()> + 'static) {
    let b = Button::with_label(tr(s));
    b.add_css_class("suggested-action");
    let status = label("", "dim-label");
    b.connect_clicked({
        let status = status.clone();
        move |_| match f() {
            Ok(()) => status.set_text(tr("Guardado")),
            Err(e) => status.set_text(&e),
        }
    });
    let line = Row::new(Horizontal, 12);
    line.append(&b);
    line.append(&status);
    row.append(&line)
}
#[allow(deprecated)]
fn settings(win: &gtk::ApplicationWindow) -> Row {
    let page = Row::new(Vertical, 12);
    page.append(&label("Helion Core", "title-1"));
    let start = gtk::CheckButton::with_label(tr("Mostrar esta pantalla al iniciar"));
    start.set_active(enabled());
    let warning = label("", "error");
    warning.set_visible(false);
    start.connect_toggled({
        let warning = warning.clone();
        move |b| {
            let path = cfg().join("skip-home");
            let result = if b.is_active() {
                fs::remove_file(path).map_err(|e| e.to_string())
            } else {
                save(&path, b"1")
            };
            warning.set_visible(result.is_err());
            if let Err(e) = result {
                warning.set_text(&e)
            }
        }
    });
    page.append(&start);
    page.append(&warning);
    page.append(&gtk::Separator::new(Horizontal));
    page.append(&label("Nextcloud", "title-3"));
    page.append(&label(
        "Carpeta predeterminada para nuevos vínculos. Activa la sincronización en cada archivo.",
        "dim-label",
    ));
    let line = Row::new(Horizontal, 8);
    let entry = gtk::Entry::builder()
        .hexpand(true)
        .text(cloud::preferred())
        .placeholder_text("https://…/remote.php/dav/files/…")
        .build();
    let pick = Button::from_icon_name("folder-open-symbolic");
    pick.set_tooltip_text(Some(tr("Elegir carpeta…")));
    let parent = win.downgrade();
    pick.connect_clicked({
        let entry = entry.clone();
        move |_| {
            let entry = entry.clone();
            gtk::FileDialog::new().select_folder(
                parent.upgrade().as_ref(),
                gio::Cancellable::NONE,
                move |r| {
                    if let Ok(f) = r
                        && let Some(path) = f.path()
                    {
                        entry.set_text(&path.to_string_lossy())
                    }
                },
            )
        }
    });
    line.append(&entry);
    line.append(&pick);
    page.append(&line);
    action(&page, "Guardar", move || {
        let text = entry.text();
        let s = text.trim();
        if s.is_empty() {
            return save(&cfg().join("nextcloud"), b"");
        }
        if s.starts_with('/') && !Path::new(s).is_dir() {
            return Err(tr("Carpeta no disponible").into());
        }
        cloud::prefer(s)
    });
    page.append(&gtk::Separator::new(Horizontal));
    page.append(&label("Impresoras", "title-3"));
    let p = print();
    let names = gtk::StringList::new(&[tr("Predeterminada del sistema")]);
    let printers = gtk::DropDown::new(Some(names.clone()), gtk::Expression::NONE);
    if !p.printer.is_empty() {
        names.append(&p.printer);
        printers.set_selected(1)
    }
    let weak: glib::SendWeakRef<_> = names.downgrade().into();
    gtk::enumerate_printers(
        move |printer| {
            if !printer.is_virtual()
                && let Some(names) = weak.upgrade()
            {
                let name = printer.name();
                if !(1..names.n_items()).any(|i| names.string(i).as_ref() == Some(&name)) {
                    names.append(&name)
                }
            }
            false
        },
        false,
    );
    page.append(&printers);
    let gray = gtk::CheckButton::with_label(tr("Escala de grises"));
    gray.set_active(p.grayscale);
    let both = gtk::CheckButton::with_label(tr("Doble cara · borde largo"));
    both.set_active(p.duplex);
    let row = Row::new(Horizontal, 12);
    row.append(&gray);
    row.append(&both);
    page.append(&row);
    action(&page, "Guardar", move || {
        let i = printers.selected();
        let printer = if i == 0 {
            String::new()
        } else {
            names.string(i).unwrap_or_default().to_string()
        };
        let prefs = Print {
            printer,
            grayscale: gray.is_active(),
            duplex: both.is_active(),
        };
        save(
            &cfg().join("print.json"),
            &serde_json::to_vec(&prefs).map_err(|e| e.to_string())?,
        )
    });
    if glib::find_program_in_path("gnome-control-center").is_some() {
        let b = button(
            "preferences-system-symbolic",
            "Configurar impresoras del sistema",
        );
        b.connect_clicked(|_| {
            let _ = std::process::Command::new("gnome-control-center")
                .arg("printers")
                .spawn();
        });
        page.append(&b)
    }
    page
}
pub fn logo(image: &gtk::Image, show: impl Fn() + 'static) -> Button {
    let b = Button::builder()
        .child(image)
        .tooltip_text(tr("Inicio"))
        .build();
    b.add_css_class("flat");
    b.connect_clicked(move |_| show());
    b
}
pub struct Template {
    pub name: &'static str,
    pub preview: gtk::DrawingArea,
    pub create: Box<dyn Fn()>,
}
pub fn show(
    app: &impl IsA<gtk::Application>,
    title: &'static str,
    svg: &'static [u8],
    templates: Vec<Template>,
    previous: Vec<PathBuf>,
    open: impl Fn(PathBuf) + 'static,
) {
    if let Some(w) = app
        .windows()
        .iter()
        .find(|w| w.widget_name() == "helion-home")
    {
        w.present();
        return;
    }
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title(title)
        .default_width(990)
        .default_height(660)
        .build();
    win.set_widget_name("helion-home");
    win.set_titlebar(Some(&gtk::HeaderBar::new()));
    let root = Row::new(Horizontal, 0);
    win.set_child(Some(&root));
    let side = Row::new(Vertical, 8);
    side.set_margin_top(22);
    side.set_margin_start(16);
    side.set_margin_end(16);
    let logo = gtk::Image::from_gicon(&gio::BytesIcon::new(&glib::Bytes::from_static(svg)));
    logo.set_pixel_size(54);
    logo.set_halign(gtk::Align::Start);
    side.append(&logo);
    let name = label(title, "title-2");
    name.set_margin_bottom(20);
    side.append(&name);
    root.append(&side);
    root.append(&gtk::Separator::new(Vertical));
    let stack = gtk::Stack::builder()
        .vhomogeneous(false)
        .hhomogeneous(false)
        .hexpand(true)
        .build();
    let home = Row::new(Vertical, 16);
    let options = settings(&win);
    for (key, page, icon) in [
        ("Inicio", &home, "go-home-symbolic"),
        ("Configuración", &options, "preferences-system-symbolic"),
    ] {
        let scroll = gtk::ScrolledWindow::builder()
            .child(page)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        page.set_margin_top(26);
        page.set_margin_bottom(24);
        page.set_margin_start(26);
        page.set_margin_end(26);
        stack.add_named(&scroll, Some(key));
        let b = button(icon, key);
        b.add_css_class("flat");
        let s = stack.clone();
        b.connect_clicked(move |_| s.set_visible_child_name(key));
        side.append(&b)
    }
    root.append(&stack);
    let open = Rc::new(open);
    let browse = button("document-open-symbolic", "Abrir");
    browse.add_css_class("suggested-action");
    let parent = win.downgrade();
    browse.connect_clicked({
        let open = open.clone();
        move |_| {
            let Some(w) = parent.upgrade() else { return };
            let parent = parent.clone();
            let open = open.clone();
            gtk::FileDialog::new().open(Some(&w), gio::Cancellable::NONE, move |r| {
                if let Ok(f) = r
                    && let Some(p) = f.path()
                    && let Some(w) = parent.upgrade()
                {
                    open(p);
                    w.close()
                }
            })
        }
    });
    side.append(&browse);
    home.append(&label("Nuevo", "title-1"));
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(1)
        .max_children_per_line(5)
        .homogeneous(true)
        .column_spacing(6)
        .row_spacing(6)
        .build();
    let keys = gtk::EventControllerKey::new();
    let first = gtk::glib::WeakRef::<Button>::new();
    for (i, t) in templates.into_iter().enumerate() {
        let tile = Row::new(Vertical, 10);
        t.preview.set_size_request(104, 114);
        tile.set_margin_top(12);
        tile.set_margin_bottom(12);
        t.preview.set_margin_start(8);
        t.preview.set_margin_end(8);
        tile.append(&t.preview);
        let text = label(t.name, "heading");
        text.set_justify(gtk::Justification::Center);
        text.set_xalign(0.5);
        text.set_max_width_chars(14);
        tile.append(&text);
        let b = Button::builder().child(&tile).build();
        b.add_css_class("card");
        if i == 0 {
            first.set(Some(&b));
        }
        let parent = win.downgrade();
        b.connect_clicked(move |_| {
            (t.create)();
            if let Some(w) = parent.upgrade() {
                w.close()
            }
        });
        grid.insert(&b, -1)
    }
    keys.connect_key_pressed(move |_, key, _, state| {
        if state.intersection(gtk::accelerator_get_default_mod_mask())
            == gtk::gdk::ModifierType::CONTROL_MASK
        {
            match key {
                gtk::gdk::Key::o => browse.emit_clicked(),
                gtk::gdk::Key::n => {
                    if let Some(b) = first.upgrade() {
                        b.emit_clicked()
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
    home.append(&grid);
    home.append(&label("Recientes", "title-2"));
    let mut count = 0;
    for path in recent(title)
        .into_iter()
        .chain(previous)
        .filter(|p| p.is_file())
        .take(12)
    {
        let b = Button::new();
        b.add_css_class("flat");
        let row = Row::new(Vertical, 3);
        for (s, class) in [
            (path.file_name().unwrap_or_default(), "heading"),
            (
                path.parent().unwrap_or(Path::new("")).as_os_str(),
                "dim-label",
            ),
        ] {
            let l = Label::builder()
                .label(s.to_string_lossy())
                .xalign(0.)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .build();
            l.add_css_class(class);
            row.append(&l)
        }
        b.set_child(Some(&row));
        let parent = win.downgrade();
        let open = open.clone();
        b.connect_clicked(move |_| {
            open(path.clone());
            if let Some(w) = parent.upgrade() {
                w.close()
            }
        });
        home.append(&b);
        count += 1
    }
    if count == 0 {
        home.append(&label(
            "Aquí aparecerán los archivos que abras o guardes.",
            "dim-label",
        ))
    }
    win.present()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_separate() {
        for i in 0..16 {
            remember("Docs", Path::new(&i.to_string()))
        }
        remember("Docs", Path::new("8"));
        assert_eq!(recent("Docs").len(), 12);
        assert_eq!(recent("Docs")[0], Path::new("8"));
        assert!(recent("Sheets").is_empty())
    }
}
