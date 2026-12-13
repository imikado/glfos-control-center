//! Coordination des pages du panneau : état « occupé », relevé périodique de
//! `scx_loader`, lancement des tâches hors du thread GTK (§7).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_scheduler::change::Feedback;
use glfos_panel_scheduler::shared::Intent;
use glfos_panel_scheduler::Backend;
use glfos_panel_view::ViewServices;
use gtk::{gio, glib};

/// Relevé de l'état réel : `scx_loader` n'émet pas `PropertiesChanged` (§6.6).
const POLL_SECONDS: u32 = 2;

/// Une page de fonctionnalité, disposée par la page d'accueil.
pub(crate) trait FeatureGroup {
    /// Groupes de lignes de la fonctionnalité.
    fn widgets(&self) -> Vec<adw::PreferencesGroup>;
    /// Met à jour les widgets d'après le backend et l'état « occupé ».
    fn refresh(&self);
}

/// État commun aux pages du panneau.
pub(crate) struct Hub {
    pub(crate) backend: Rc<RefCell<Backend>>,
    services: Rc<dyn ViewServices>,
    busy: Cell<bool>,
    polling: Cell<bool>,
    groups: RefCell<Vec<Rc<dyn FeatureGroup>>>,
}

impl Hub {
    pub(crate) fn new(backend: Rc<RefCell<Backend>>, services: Rc<dyn ViewServices>) -> Rc<Self> {
        Rc::new(Hub {
            backend,
            services,
            busy: Cell::new(false),
            polling: Cell::new(false),
            groups: RefCell::new(Vec::new()),
        })
    }

    pub(crate) fn set_groups(&self, groups: Vec<Rc<dyn FeatureGroup>>) {
        *self.groups.borrow_mut() = groups;
    }

    /// Une action est en cours : les commandes sont grisées.
    pub(crate) fn is_busy(&self) -> bool {
        self.busy.get()
    }

    /// Met à jour toutes les pages.
    pub(crate) fn refresh(&self) {
        let groups = self.groups.borrow().clone();
        for group in groups {
            group.refresh();
        }
    }

    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.refresh();
    }

    fn report(&self, feedback: Feedback) {
        match feedback {
            Feedback::Done => {}
            Feedback::Denied => self
                .services
                .toast(&gettext("Authorization was refused or cancelled")),
            Feedback::Failed(message) => self.services.toast(&format!(
                "{} {}",
                gettext("Couldn't apply the change:"),
                message
            )),
            Feedback::BootFailed(message) => self.services.toast(&message),
        }
    }

    /// Lance, change ou arrête l'ordonnanceur. Réglage immédiat : aucune
    /// modification en attente, l'état affiché est relu du service ensuite.
    pub(crate) fn change(self: &Rc<Self>, intent: Intent) {
        if self.busy.get() {
            return;
        }
        let job = self.backend.borrow_mut().begin_change(intent);
        self.set_busy(true);
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            match gio::spawn_blocking(job).await {
                Ok(outcome) => {
                    let feedback = this.backend.borrow_mut().finish_change(outcome);
                    this.report(feedback);
                }
                Err(_) => this.services.toast(&gettext("The change did not complete")),
            }
            this.set_busy(false);
        });
    }

    /// Enregistre (ou efface) l'ordonnanceur lancé au démarrage.
    pub(crate) fn set_boot(self: &Rc<Self>, enable: bool) {
        if self.busy.get() {
            return;
        }
        let job = self.backend.borrow().boot_job(enable);
        self.set_busy(true);
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            match gio::spawn_blocking(job).await {
                Ok(outcome) => {
                    let feedback = this.backend.borrow_mut().finish_boot(outcome);
                    this.report(feedback);
                }
                Err(_) => this.services.toast(&gettext("The change did not complete")),
            }
            this.set_busy(false);
        });
    }

    /// Choisit l'ordonnanceur quand rien ne tourne : seuls les modes proposés
    /// changent, rien n'est lancé.
    pub(crate) fn select_idle(self: &Rc<Self>, sched: &str) {
        self.backend.borrow_mut().select_scheduler(sched);
        self.refresh();
        // Les modes de ce nouvel ordonnanceur sont lus au prochain relevé.
        self.poll_now();
    }

    fn poll_now(self: &Rc<Self>) {
        if self.polling.get() || self.busy.get() {
            return;
        }
        self.polling.set(true);
        let job = self.backend.borrow().poll_job();
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            if let Ok(poll) = gio::spawn_blocking(job).await {
                // Un changement a démarré entre-temps : son résultat fera foi.
                if !this.busy.get() {
                    this.backend.borrow_mut().apply_poll(poll);
                    this.refresh();
                }
            }
            this.polling.set(false);
        });
    }

    /// Relève l'état toutes les 2 s, **seulement quand le panneau est
    /// visible** (`anchor` affiché). S'arrête avec le widget.
    pub(crate) fn start_polling(self: &Rc<Self>, anchor: &impl IsA<gtk::Widget>) {
        let anchor = anchor.upcast_ref::<gtk::Widget>().downgrade();
        let this = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(u64::from(POLL_SECONDS)), move || {
            let (Some(hub), Some(anchor)) = (this.upgrade(), anchor.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if anchor.is_mapped() {
                hub.poll_now();
            }
            glib::ControlFlow::Continue
        });
    }
}
