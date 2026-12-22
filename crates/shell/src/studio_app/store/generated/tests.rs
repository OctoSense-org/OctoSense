use super::*;

fn project(root: &Path) -> StudioProject {
    create_from_idea_at(root, "Tiny counter", StylePreset::LiquidOrb).unwrap()
}

#[test]
fn same_title_drafts_never_share_a_workspace() {
    let a = build_from_idea("Counter", StylePreset::LiquidOrb);
    let b = build_from_idea("Counter", StylePreset::LiquidOrb);
    assert_ne!(a.id, b.id);
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
mod ready {
    use super::*;
    use std::fs;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("studio-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ready(root: &Path, project: &StudioProject, text: &str) -> PathBuf {
        let dir = root.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(dir.join("art")).unwrap();
        fs::write(
            dir.join("main.splash"),
            format!("View{{Label{{text: {text:?}}}}}"),
        )
        .unwrap();
        fs::write(dir.join("art/icon.png"), [0, 1, 255]).unwrap();
        let mut manifest = generate_manifest(&project.app_id, "Mint Counter", "0.1.0");
        manifest["integrity"]["bundle_blake3"] =
            json!(octosense_app_policy::digest_dir(&dir).unwrap());
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        dir
    }

    #[test]
    fn legacy_template_score_cannot_approve_a_generated_revision() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let mut p = create_from_template_at(root, "parislumiere").unwrap();
        let mut route = begin(root, &mut p).unwrap();
        let src = ready(root, &p, "First");
        route
            .capture(root, &route.turn.clone(), &route.folder.clone(), &p.app_id, &src, || Ok(()))
            .unwrap();
        let token = pending_generated(&p).unwrap();
        apply_at(root, &mut p, &token).unwrap();
        assert!(p.ux_score.is_none());

        // Old saved projects retained the template rating even after Apply.
        let mut legacy = json!(p);
        legacy["ux_score"] = json!(96);
        let mut p: StudioProject = serde_json::from_value(legacy).unwrap();
        let report = run_preflight_at(root, &p);
        assert!(!report.all_passed);
        assert!(report.checks.iter().any(|c| c.status == CheckStatus::Unmeasured && c.label == "UX not measured"));
        assert!(prepare_apphub_submission_at(root, &mut p).is_err());
        assert!(!p.published_to_hub);
        let pack: Value = serde_json::from_slice(
            &fs::read(export_share_pack_at(root, &mut p).unwrap()).unwrap(),
        ).unwrap();
        assert!(pack["ux_score"].is_null());
        assert_eq!(pack["main_splash"], "View{Label{text: \"First\"}}");
    }

    #[test]
    fn populated_warning_survives_clear_and_stays_with_its_own_proposal() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let mut p = project(root);
        let mut route = begin(root, &mut p).unwrap();
        let turn = route.turn.clone();
        let folder = route.folder.clone();
        let src = ready(root, &p, "First");
        route.capture(root, &turn, &folder, &p.app_id, &src, || Ok(())).unwrap();
        let first = pending_generated(&p).unwrap();
        route.bind_instance("one");
        route.record_contrast("unrelated", "one", "low_contrast");
        route.record_contrast(&turn, "other", "low_contrast");
        assert_eq!(review_contrast(&p), Some("Check text contrast in Review"));
        route.record_contrast(&turn, "one", "no_low_contrast_found");
        assert!(review_contrast(&p).is_none());
        route.record_contrast(&turn, "one", "unknown");
        assert_eq!(review_contrast(&p), Some("Check text contrast in Review"));
        route.record_contrast(&turn, "one", "low_contrast");
        route.record_contrast(&turn, "one", "no_low_contrast_found");
        assert_eq!(review_contrast(&p), Some("Low text contrast detected"));
        assert_eq!(pending_generated(&p).unwrap(), first);
        route.capture(root, &turn, &folder, &p.app_id, &src, || Ok(())).unwrap();
        route.bind_instance("reopened");
        route.record_contrast(&turn, "reopened", "no_low_contrast_found");
        assert_eq!(review_contrast(&p), Some("Low text contrast detected"));
        let next = ready(root, &p, "Second");
        route.capture(root, &turn, &folder, &p.app_id, &next, || Ok(())).unwrap();
        route.bind_instance("two");
        route.record_contrast(&turn, "one", "low_contrast");
        assert_eq!(review_contrast(&p), Some("Check text contrast in Review"));
        let token = pending_generated(&p).unwrap();
        assert_ne!(token, first);
        route.record_contrast(&turn, "two", "low_contrast");
        assert_eq!(review_contrast(&p), Some("Low text contrast detected"));
        apply_at(root, &mut p, &token).unwrap();
        assert!(review_contrast(&p).is_none());
        assert!(has_generated(&p));
    }

    #[test]
    fn ready_is_reviewable_after_restart_and_only_apply_changes_the_saved_version() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let mut p = project(root);
        let template = fs::read(source_dir(root, &p).join("main.splash")).unwrap();
        let mut route = begin(root, &mut p).unwrap();
        let src = ready(root, &p, "First");
        assert!(pending_generated(&p).is_none());
        assert_eq!(p.version, 1);
        let turn = route.turn.clone();
        let folder = route.folder.clone();
        assert!(route
            .capture(root, &turn, &folder, &p.app_id, &src, || Ok(()))
            .unwrap());
        let first = pending_generated(&p).unwrap();
        let second = ready(root, &p, "Second");
        route.follow_up(Some(&turn), "follow-up");
        route
            .capture(root, "follow-up", &folder, &p.app_id, &second, || Ok(()))
            .unwrap();
        let token = pending_generated(&p).unwrap();
        assert_ne!(first, token);
        route
            .capture(root, &turn, &folder, &p.app_id, &src, || Ok(()))
            .unwrap();
        fs::remove_dir_all(second).unwrap();
        let mut loaded = load_all_projects_at(root)
            .into_iter()
            .find(|other| other.id == p.id)
            .unwrap();
        assert_eq!(pending_generated(&loaded).as_ref(), Some(&token));
        assert_eq!(
            fs::read(source_dir(root, &loaded).join("main.splash")).unwrap(),
            template
        );
        assert!(export_share_pack_at(root, &mut loaded).is_err());
        assert!(apply_at(root, &mut loaded, &first).is_err());
        apply_at(root, &mut loaded, &token).unwrap();
        assert_eq!(loaded.version, 2);
        assert!(pending_generated(&loaded).is_none());
        assert!(apply_at(root, &mut p, &token).is_err(), "stale view");
        write_project_files_at(root, &loaded).unwrap();
        let saved = source_dir(root, &loaded);
        let pack: Value = serde_json::from_slice(
            &fs::read(export_share_pack_at(root, &mut loaded).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            pack["manifest"],
            fs::read_to_string(saved.join("manifest.json")).unwrap()
        );
        assert_eq!(pack["main_splash"], "View{Label{text: \"Second\"}}");
        assert_eq!(pack["files_base64"]["art/icon.png"], "AAH/");
        assert_eq!(pack["version"], "0.1.0");
        assert!(pack["ux_score"].is_null());

        let mut next = begin(root, &mut loaded).unwrap();
        assert_ne!(next.folder, folder);
        let seed = next.seed(root).unwrap();
        assert_eq!(
            seed["main.splash"],
            fs::read(saved.join("main.splash")).unwrap()
        );
        let main = &seed["main.splash"];
        assert_eq!(next.main_splash_changed(&turn, main), None, "earlier turn");
        assert_eq!(next.main_splash_changed(&next.turn, main), Some(false));
        assert_eq!(next.main_splash_changed(&next.turn, b"View{}"), Some(true));
        assert_eq!(seed["art/icon.png"], vec![0, 1, 255]);
        next.capture(
            root,
            &next.turn.clone(),
            &next.folder.clone(),
            &loaded.app_id,
            &src,
            || Ok(()),
        )
        .unwrap();
        let token = pending_generated(&loaded).unwrap();
        apply_at(root, &mut loaded, &token).unwrap();
        assert_eq!(loaded.version, 3);
        rollback_snapshot_at(root, &mut loaded).unwrap();
        assert_eq!(source_dir(root, &loaded), saved);
        rollback_snapshot_at(root, &mut loaded).unwrap();
        assert!(!has_generated(&loaded));
        assert_eq!(
            fs::read(source_dir(root, &loaded).join("main.splash")).unwrap(),
            template
        );
        assert_eq!(loaded.title, "Tiny counter");
        assert!(loaded.share_path.is_none());
    }

    #[test]
    fn reject_other_drafts_turns_edits_and_mutated_manifests_or_files() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let mut p = project(root);
        let mut other = project(root);
        other.app_id = p.app_id.clone();
        let mut origin = begin(root, &mut p).unwrap();
        let other_route = begin(root, &mut other).unwrap();
        let turn = origin.turn.clone();
        let folder = origin.folder.clone();
        let src = ready(root, &p, "Mine");
        assert!(!origin
            .capture(root, &other_route.turn, &folder, &p.app_id, &src, || Ok(()))
            .unwrap());
        assert!(!origin
            .capture(root, &turn, &other_route.folder, &p.app_id, &src, || Ok(()))
            .unwrap());
        assert!(!origin
            .capture(
                root,
                &turn,
                &folder,
                "dev.studio.someone-else",
                &src,
                || Ok(()),
            )
            .unwrap());
        assert!(pending_generated(&p).is_none());
        assert!(origin
            .capture(root, &turn, &folder, &p.app_id, &src, || Err(
                "revoked".into()
            ))
            .is_err());
        assert!(pending_generated(&p).is_none());
        origin
            .capture(root, &turn, &folder, &p.app_id, &src, || Ok(()))
            .unwrap();
        let token = pending_generated(&p).unwrap();
        assert!(apply_at(root, &mut other, &token).is_err());
        let mut edited = p.clone();
        edited.idea.push('!');
        assert!(apply_at(root, &mut edited, &token).is_err());
        let path = candidate_dir(root, &p, &token).unwrap();
        for file in ["manifest.json", "art/icon.png", "main.splash"] {
            let original = fs::read(path.join(file)).unwrap();
            let mut changed = original.clone();
            changed.push(b' ');
            fs::write(path.join(file), changed).unwrap();
            assert!(apply_at(root, &mut p, &token).is_err(), "{file}");
            fs::write(path.join(file), original).unwrap();
        }
        assert_eq!(p.version, 1);
        invalidate_request(&mut p);
        assert!(pending_generated(&p).is_none());
        assert!(apply_at(root, &mut p, &token).is_err());
    }
}
