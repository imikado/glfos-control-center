//! État global : barre d'attente, branchement, dernière application,
//! mise à jour glf-update en cours (§3.3, §5.8, §5.9).

use super::*;

impl Window {
    /// Recalcule la barre d'attente et les pastilles au prochain passage de
    /// la boucle (les vues appellent `pending_changed` pendant leurs rappels).
    pub fn schedule_pending_update(&self) {
        if self.0.pending_scheduled.replace(true) {
            return;
        }
        let w = self.clone();
        glib::idle_add_local_once(move || {
            w.0.pending_scheduled.set(false);
            w.update_pending();
        });
    }

    /// Nombre de modifications en attente (au moins une par panneau modifié).
    pub fn pending_count(&self) -> usize {
        self.0
            .panels
            .iter()
            .filter(|s| s.has_pending())
            .map(|s| {
                s.backend
                    .try_borrow()
                    .map(|b| b.pending_summary().len().max(1))
                    .unwrap_or(1)
            })
            .sum()
    }

    pub(super) fn update_pending(&self) {
        for slot in &self.0.panels {
            let pending = slot.has_pending();
            slot.dot.set_visible(pending);
            let label = if pending {
                format!("{}, {}", slot.title(), gettext("pending changes"))
            } else {
                slot.title()
            };
            slot.row
                .update_property(&[gtk::accessible::Property::Label(&label)]);
        }
        self.0.pending_bar.set_count(self.pending_count());
    }

    /// Active ou non **Appliquer** selon le branchement et l'état.
    pub fn update_apply_sensitivity(&self) {
        let inner = &self.0;
        let issues = inner.wiring_issues.borrow();
        if inner.busy.get() {
            inner.pending_bar.set_apply_enabled(
                false,
                Some(&gettext("An application is already in progress")),
            );
        } else if let Some(first) = issues.first() {
            inner
                .pending_bar
                .set_apply_enabled(false, Some(&first.message));
        } else {
            inner.pending_bar.set_apply_enabled(true, None);
        }
    }

    /// Branchement au lancement (§5.8 : pkexec, helper) ; en cas de problème,
    /// bandeau et **Appliquer** désactivé.
    pub fn check_wiring(&self) {
        let preflight = self.0.comp.preflight.clone();
        let w = self.clone();
        glib::spawn_future_local(async move {
            let issues = gio::spawn_blocking(move || preflight.wiring())
                .await
                .unwrap_or_else(|_| vec![Issue::error("wiring check failed")]);
            w.set_wiring(issues);
        });
    }

    /// Enregistre le résultat du contrôle de branchement.
    pub fn set_wiring(&self, issues: Vec<Issue>) {
        let inner = &self.0;
        match issues.first() {
            Some(first) => {
                // Le message dit déjà que l'application est impossible.
                inner
                    .wiring_banner
                    .set_title(&glfos_ui_kit::gtk_text(&first.message));
                inner.wiring_banner.set_revealed(true);
            }
            None => inner.wiring_banner.set_revealed(false),
        }
        *inner.wiring_issues.borrow_mut() = issues;
        self.update_apply_sensitivity();
    }

    pub(super) fn check_last_apply(&self) {
        let comp_demo = self.0.comp.demo.clone();
        let simulated = self.0.comp.is_simulated();
        let ports: Ports = self.0.comp.ports.clone();
        let w = self.clone();
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || {
                let read = match comp_demo {
                    Some(scenario) => Ok(crate::demo::last_apply(&scenario)),
                    None => ports
                        .fs
                        .read(&ports.paths.last_apply())
                        .map_err(|e| e.to_string()),
                };
                // Un résultat déjà montré n'est pas remontré (marque écrite ici,
                // hors du thread GTK).
                match read {
                    Ok(Some(bytes))
                        if !crate::compose::last_apply_unseen(
                            simulated,
                            &last_apply::content_key(&bytes),
                        ) =>
                    {
                        Ok(None)
                    }
                    other => other,
                }
            })
            .await;
            let Ok(read) = read else {
                return;
            };
            w.show_last_apply(read);
        });
    }

    pub(super) fn show_last_apply(&self, read: Result<Option<Vec<u8>>, String>) {
        let inner = &self.0;
        let path = inner.comp.ports.paths.last_apply();
        let (title, detail) = match read {
            Ok(None) => return,
            Err(error) => (
                gettext("The result of the last application cannot be read"),
                format!("{}: {error}", path.display()),
            ),
            Ok(Some(bytes)) => match last_apply::parse(&bytes) {
                Err(error) => (
                    gettext("The result of the last application cannot be read"),
                    format!("{}: {error}", path.display()),
                ),
                Ok(last) if last.status == glfos_panel_api::ResultStatus::Success => {
                    if !last.reboot_required {
                        return;
                    }
                    (
                            gettext("The last application succeeded; restart the computer to use the new configuration"),
                            String::new(),
                        )
                }
                Ok(last) => {
                    let when = glfos_ui_kit::time::local_datetime(last.finished);
                    (
                        gettext("The last application of changes failed"),
                        [
                            when,
                            last.reason.unwrap_or_default(),
                            last.message.unwrap_or_default(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    )
                }
            },
        };
        inner
            .last_apply_banner
            .set_title(&glfos_ui_kit::gtk_text(&title));
        if detail.is_empty() {
            inner
                .last_apply_banner
                .set_button_label(Some(&gettext("_Dismiss")));
        } else {
            inner
                .last_apply_banner
                .set_button_label(Some(&gettext("_Details")));
            *inner.last_apply_detail.borrow_mut() = Some((title, detail));
        }
        inner.last_apply_banner.set_revealed(true);
    }

    /// Surveillance de glf-update toutes les 2 s, fenêtre visible (§5.9).
    pub(super) fn start_update_polling(&self) {
        let weak = self.weak();
        let tick = move || {
            let Some(inner) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if inner.window.is_visible() && !inner.update_poll_in_flight.replace(true) {
                let w = Window(inner);
                glib::spawn_future_local(async move { w.poll_update().await });
            }
            glib::ControlFlow::Continue
        };
        tick();
        glib::timeout_add_local(Duration::from_secs(2), tick);
    }

    pub(super) async fn poll_update(&self) {
        let updates = self.0.comp.ports.updates.clone();
        let status = gio::spawn_blocking(move || updates.status()).await;
        self.0.update_poll_in_flight.set(false);
        let Ok(Ok(status)) = status else {
            return;
        };
        let inner = &self.0;
        match &status.running {
            Some(running) => {
                inner.update_banner.set_title(&glfos_ui_kit::gtk_text(
                    &update_dialog::banner_text(running.since),
                ));
                inner.update_banner.set_revealed(true);
            }
            None => inner.update_banner.set_revealed(false),
        }
        let was_running = inner.update_running.replace(status.running.is_some());
        if was_running && status.running.is_none() && !inner.busy.get() {
            // La mise à jour a pu changer le système : relecture des panneaux
            // sans modification en attente (§5.9).
            if !matches!(
                status.last_result,
                Some(glfos_core::contract::LastRebuild::Failure(_))
            ) {
                inner.toaster.toast(&gettext(
                    "The GLF OS update is finished; panels are reloaded.",
                ));
            }
            self.reload_all(true).await;
        }
    }
}
