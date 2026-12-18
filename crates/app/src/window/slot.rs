//! Panneaux dans la fenêtre : construction, chargement asynchrone (§4.3),
//! état `Degraded` / `Hidden`, vue construite à la première ouverture.

use super::*;

/// État de chargement d'un panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LoadState {
    /// Pas de chargement en cours.
    Idle,
    /// `load_job()` tourne sur un thread de travail.
    Loading,
}

/// Un panneau dans la fenêtre.
pub struct PanelSlot {
    /// Descripteur.
    pub descriptor: &'static PanelDescriptor,
    /// Backend partagé avec la vue.
    pub backend: Rc<RefCell<dyn PanelBackend>>,
    pub(super) view: Box<dyn PanelView>,
    pub(super) load: Cell<LoadState>,
    pub(super) loaded_once: Cell<bool>,
    pub(super) built: Cell<bool>,
    pub(super) hidden: Cell<bool>,
    pub(super) navigation: adw::NavigationView,
    pub(super) stack: gtk::Stack,
    pub(super) issues: gtk::Box,
    pub(super) holder: gtk::Box,
    pub(super) row: gtk::ListBoxRow,
    pub(super) dot: gtk::Image,
    pub(super) waiters: RefCell<Vec<async_channel::Sender<()>>>,
}

impl PanelSlot {
    /// Vrai si le panneau a des modifications en attente (sans paniquer si
    /// le backend est emprunté ailleurs).
    pub fn has_pending(&self) -> bool {
        self.backend
            .try_borrow()
            .map(|b| b.has_pending_changes())
            .unwrap_or(false)
    }

    /// Titre traduit.
    pub fn title(&self) -> String {
        gettext(self.descriptor.title)
    }

    /// Met à jour la vue après un changement d'état du backend.
    pub fn refresh_view(&self) {
        if self.built.get() {
            self.view.refresh();
        }
    }
}

impl Window {
    pub(super) fn make_slot(panel: RegisteredPanel) -> PanelSlot {
        let RegisteredPanel {
            descriptor,
            backend,
            view,
        } = panel;
        let title = gettext(descriptor.title);

        // Ligne de la barre latérale : icône, titre, pastille « modifié ».
        let icon = gtk::Image::from_icon_name(descriptor.icon_name);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let label = gtk::Label::builder()
            .label(&title)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let dot = gtk::Image::builder()
            .icon_name("media-record-symbolic")
            .visible(false)
            .tooltip_text(gettext("Pending changes"))
            .css_classes(["accent"])
            .build();
        dot.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Pending changes",
        ))]);
        let row_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        row_box.append(&icon);
        row_box.append(&label);
        row_box.append(&dot);
        let row = gtk::ListBoxRow::builder().child(&row_box).build();
        row.set_widget_name(descriptor.id);
        row.update_property(&[gtk::accessible::Property::Label(&title)]);

        // Page racine du panneau : barre de titre, problèmes, vue.
        let spinner_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .build();
        let spinner = adw::Spinner::builder()
            .width_request(32)
            .height_request(32)
            .build();
        let loading = gtk::Label::new(Some(&gettext("Loading…")));
        loading.set_accessible_role(gtk::AccessibleRole::Status);
        spinner_box.append(&spinner);
        spinner_box.append(&loading);
        let issues = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(12)
            .margin_end(12)
            .margin_top(12)
            .visible(false)
            .build();
        let holder = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .vexpand(true)
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&issues);
        content.append(&holder);
        let stack = gtk::Stack::new();
        stack.add_named(&spinner_box, Some("loading"));
        stack.add_named(&content, Some("content"));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&stack));
        let root = adw::NavigationPage::builder()
            .title(title.as_str())
            .tag(descriptor.id)
            .child(&toolbar)
            .build();
        let navigation = adw::NavigationView::new();
        navigation.add(&root);

        PanelSlot {
            descriptor,
            backend,
            view,
            load: Cell::new(LoadState::Idle),
            loaded_once: Cell::new(false),
            built: Cell::new(false),
            hidden: Cell::new(false),
            navigation,
            stack,
            issues,
            holder,
            row,
            dot,
            waiters: RefCell::new(Vec::new()),
        }
    }

    pub(super) fn build_view(&self, index: usize) {
        let slot = &self.0.panels[index];
        if slot.built.replace(true) {
            return;
        }
        let ctx = ViewContext {
            navigation: slot.navigation.clone(),
            services: Rc::new(Services {
                inner: self.weak(),
                index,
            }),
        };
        let widget = slot.view.build(&ctx);
        widget.set_vexpand(true);
        slot.holder.append(&widget);
        self.notify_visibility();
    }

    /// Signale à chaque vue construite si son panneau est celui affiché.
    pub(super) fn notify_visibility(&self) {
        let visible = self.0.content_stack.visible_child_name();
        for slot in &self.0.panels {
            if slot.built.get() {
                slot.view
                    .set_visible(visible.as_deref() == Some(slot.descriptor.id));
            }
        }
    }

    /// Charge (ou recharge) un panneau : `load_job()` sur un thread de
    /// travail, puis `on_loaded()` / `on_load_failed()` sur le thread GTK
    /// (§4.3). Se termine quand le chargement en cours est intégré.
    pub async fn load_panel(&self, index: usize) {
        self.load_panel_as(index, false).await;
    }

    /// Comme [`load_panel`](Self::load_panel) ; avec `rebase`, l'état lu est
    /// intégré par `PanelBackend::rebase`, qui garde les modifications en
    /// attente (§5.9).
    pub async fn load_panel_as(&self, index: usize, rebase: bool) {
        let slot = self.0.panels[index].clone();
        let (tx, rx) = async_channel::bounded::<()>(1);
        slot.waiters.borrow_mut().push(tx);
        if slot.load.replace(LoadState::Loading) == LoadState::Idle {
            if !slot.loaded_once.get() {
                slot.stack.set_visible_child_name("loading");
            }
            let job = slot.backend.borrow().load_job();
            let w = self.clone();
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(job).await;
                w.finish_load(index, result, rebase);
            });
        }
        let _ = rx.recv().await;
    }

    pub(super) fn finish_load(
        &self,
        index: usize,
        result: Result<Result<Loaded, PanelError>, Box<dyn std::any::Any + Send>>,
        rebase: bool,
    ) {
        let slot = self.0.panels[index].clone();
        {
            let mut backend = slot.backend.borrow_mut();
            match result {
                Ok(Ok(loaded)) => {
                    let integrated = if rebase {
                        match backend.rebase(loaded) {
                            Ok(true) => Ok(()),
                            Ok(false) => {
                                tracing::info!(
                                    panel = slot.descriptor.id,
                                    "rebase not possible, state kept"
                                );
                                Ok(())
                            }
                            Err(error) => Err(error),
                        }
                    } else {
                        backend.on_loaded(loaded)
                    };
                    if let Err(error) = integrated {
                        tracing::warn!(panel = slot.descriptor.id, %error, "on_loaded failed");
                        backend.on_load_failed(error);
                    }
                }
                Ok(Err(error)) => {
                    tracing::warn!(panel = slot.descriptor.id, %error, "load failed");
                    backend.on_load_failed(error);
                }
                Err(_) => {
                    tracing::error!(panel = slot.descriptor.id, "load job panicked");
                    backend.on_load_failed(PanelError::Other(
                        "the panel loading task stopped unexpectedly".into(),
                    ));
                }
            }
        }
        slot.load.set(LoadState::Idle);
        slot.loaded_once.set(true);
        self.update_slot(index);
        for waiter in slot.waiters.borrow_mut().drain(..) {
            let _ = waiter.try_send(());
        }
    }

    /// Met à jour l'affichage d'un panneau après un chargement : masquage,
    /// problèmes, vue.
    pub(super) fn update_slot(&self, index: usize) {
        let slot = self.0.panels[index].clone();
        let (availability, health) = {
            let backend = slot.backend.borrow();
            (backend.availability(), backend.health())
        };
        let hidden = matches!(availability, Availability::Hidden(_));
        if let Availability::Hidden(reason) = &availability {
            tracing::info!(panel = slot.descriptor.id, reason, "panel hidden");
        }
        if slot.hidden.replace(hidden) != hidden {
            self.0.list.invalidate_filter();
            self.0.list.invalidate_headers();
        }
        let visible_id = self.0.content_stack.visible_child_name();
        if hidden && visible_id.as_deref() == Some(slot.descriptor.id) {
            self.0.content_stack.set_visible_child_name("empty");
            self.show_first();
            self.notify_visibility();
        }

        // Problèmes : ceux de `Degraded`, sinon ceux de `health()`.
        while let Some(child) = slot.issues.first_child() {
            slot.issues.remove(&child);
        }
        let (title, list): (String, Vec<Issue>) = match availability {
            Availability::Degraded(issues) => (
                gettext("This panel cannot be used: its files could not be read"),
                issues,
            ),
            _ => (gettext("Notices"), health),
        };
        let list = translate_issues(dedup_issues(list));
        if !list.is_empty() {
            slot.issues.append(&issues::issues_group(&title, &list));
        }
        slot.issues.set_visible(!list.is_empty());

        slot.stack.set_visible_child_name("content");
        if visible_id.as_deref() == Some(slot.descriptor.id) {
            self.build_view(index);
        }
        slot.refresh_view();
        self.schedule_pending_update();
    }

    /// Recharge tous les panneaux (après un succès, §3.3 point 6). Avec
    /// `keep_pending` (après glf-update, §5.9), les panneaux qui ont des
    /// modifications en attente passent par `PanelBackend::rebase` au lieu
    /// d'être ignorés.
    pub async fn reload_all(&self, keep_pending: bool) {
        for index in 0..self.0.panels.len() {
            let pending = keep_pending && self.0.panels[index].has_pending();
            self.load_panel_as(index, pending).await;
        }
    }
}

/// Traduit le message de chaque problème : c'est un msgid anglais produit par
/// le `core` (extrait via `domain_messages.rs`, BUG-QA-01-009). Un message
/// inconnu du catalogue reste tel quel ; le détail technique n'est pas traduit.
pub(super) fn translate_issues(list: Vec<Issue>) -> Vec<Issue> {
    list.into_iter()
        .map(|mut issue| {
            if !issue.message.is_empty() {
                issue.message = gettext(issue.message.as_str());
            }
            issue
        })
        .collect()
}

/// Retire les problèmes en double (même gravité, message et chemin) : un
/// message d'état ne s'affiche qu'une fois (BUG-QA-01-005), même si le
/// panneau le rapporte à la fois dans `Degraded` et `health()`.
pub(super) fn dedup_issues(list: Vec<Issue>) -> Vec<Issue> {
    let mut out: Vec<Issue> = Vec::with_capacity(list.len());
    for issue in list {
        let seen = out.iter().any(|o| {
            o.severity == issue.severity && o.message == issue.message && o.path == issue.path
        });
        if !seen {
            out.push(issue);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_identiques_affichees_une_fois() {
        let a = Issue::error("cannot read disks.nix");
        let list = vec![a.clone(), Issue::warning("autre"), a];
        let out = dedup_issues(list);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].message, "cannot read disks.nix");
        assert_eq!(out[1].message, "autre");
    }

    #[test]
    fn traduction_garde_chemin_detail_et_message_inconnu() {
        let issue = Issue::error("message sans traduction")
            .with_path("/etc/nixos/x.nix")
            .with_detail("détail technique");
        let out = translate_issues(vec![issue.clone(), Issue::warning("")]);
        assert_eq!(out[0], issue);
        assert_eq!(out[1].message, "");
    }
}
