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
    fn interactive_input_check_notice_clears_only_for_the_tested_proposal() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let mut p = project(root);
        let mut route = begin(root, &mut p).unwrap();
        let turn = route.turn.clone();
        let folder = route.folder.clone();
        let src = ready(root, &p, "First");
        route.capture(root, &turn, &folder, &p.app_id, &src, || Ok(())).unwrap();
        route.bind_instance("one");

        // Fresh proposal starts untested and surfaces the review notice.
        assert_eq!(route.input_tested(&turn, "one"), Some(false));
        assert!(review_input_notice(&p).is_some());

        // Wrong turn or wrong instance cannot mark this proposal tested.
        route.record_input_tested("other-turn", "one");
        route.record_input_tested(&turn, "other-instance");
        assert_eq!(route.input_tested(&turn, "one"), Some(false));
        assert!(review_input_notice(&p).is_some());

        // Valid studio.input on the live instance clears the notice.
        route.record_input_tested(&turn, "one");
        assert_eq!(route.input_tested(&turn, "one"), Some(true));
        assert!(review_input_notice(&p).is_none());

        // A new revision (different bundle bytes) resets input_tested.
        let next = ready(root, &p, "Second");
        route.capture(root, &turn, &folder, &p.app_id, &next, || Ok(())).unwrap();
        route.bind_instance("two");
        assert_eq!(route.input_tested(&turn, "two"), Some(false));
        assert!(review_input_notice(&p).is_some());
    }

    /// A project whose source Studio generated, as its view holds it.
    fn generated_project(root: &Path) -> StudioProject {
        let mut p = project(root);
        let mut route = begin(root, &mut p).unwrap();
        let src = ready(root, &p, "First");
        let (turn, folder) = (route.turn.clone(), route.folder.clone());
        assert!(route.capture(root, &turn, &folder, &p.app_id, &src, || Ok(())).unwrap());
        let token = pending_generated(&p).unwrap();
        apply_at(root, &mut p, &token).unwrap();
        assert!(has_generated(&p) && p.request.is_none());
        p
    }

    fn folders(root: &Path) -> Vec<std::ffi::OsString> {
        let mut names: Vec<_> = fs::read_dir(root).unwrap().flatten().map(|e| e.file_name()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_spoken_refinement_goes_to_studio_only_for_a_project_it_generated() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        // A template project has source, but not source Studio generated: a
        // build for it would start from an empty folder.
        let template = create_from_template_at(root, "parislumiere").unwrap();
        // An installed app as My Work mirrors it: a project with no
        // generated source either.
        let mut mirrored = project(root);
        mirrored.app_id = "dev.studio.assistant-made".into();
        mirrored.installed = true;
        save_project_at(root, &mirrored).unwrap();
        let p = generated_project(root);
        let before = folders(root);
        // Each has a project on disk, which was all the first lookup asked.
        for other in [&template, &mirrored] {
            assert!(tracked_projects_at(root).iter().any(|found| found.app_id == other.app_id));
            assert!(refinable_project_at(root, &other.app_id).is_none(), "{}", other.app_id);
        }
        assert_eq!(refinable_project_at(root, &p.app_id).map(|found| found.id), Some(p.id.clone()));
        // An app Studio keeps no project for is the assistant's to refine.
        assert!(refinable_project_at(root, "dev.studio.elsewhere").is_none());
        // Looking a project up writes nothing.
        assert_eq!(folders(root), before);
    }

    #[test]
    fn a_build_begun_outside_the_view_reaches_the_copy_the_view_reloads() {
        let tmp = Fixture::new();
        let root = &tmp.0;
        let view_copy = generated_project(root);
        let dir = project_dir(root, &view_copy.id);

        // Spoken over the open app: the project is read from disk and the
        // build begins on that copy. The view's own copy knows nothing of it.
        let mut spoken = refinable_project_at(root, &view_copy.app_id).unwrap();
        let mut route = begin(root, &mut spoken).unwrap();
        let (turn, folder) = (route.turn.clone(), route.folder.clone());
        assert!(view_copy.request.is_none());

        // Saved as it is, the view's copy would take the request off disk
        // and the build's result would be refused as stale.
        let request = spoken.request.clone().unwrap();
        save_project_at(root, &view_copy).unwrap();
        assert!(!matches(&on_disk(&dir).unwrap(), &request));
        save_project_at(root, &spoken).unwrap();

        // So the view reloads the project, and its copy joins the build
        // while it is still running.
        let mut adopted = on_disk(&dir).unwrap();
        restore_review_with(Some((&route.project, &route.request)), &dir, &mut adopted);
        assert_eq!(adopted.request.as_ref().map(|r| r.id.as_str()), Some(turn.as_str()));
        assert!(pending_generated(&adopted).is_none());
        let src = ready(root, &adopted, "Second");
        assert!(route.capture(root, &turn, &folder, &adopted.app_id, &src, || Ok(())).unwrap());
        let token = pending_generated(&adopted).expect("the result reaches the view's copy");

        // A save from the view now keeps the request, and the result applies.
        adopted.last_status = "Seen in Studio".into();
        save_project_at(root, &adopted).unwrap();
        assert!(matches(&on_disk(&dir).unwrap(), &request));
        apply_at(root, &mut adopted, &token).unwrap();
        assert_eq!(adopted.version, view_copy.version + 1);

        // A view that opens after the build finished reads the same result.
        let late = tracked_project_at(root, &view_copy.id).unwrap();
        assert_eq!(late.version, adopted.version);
    }

    #[test]
    fn builds_started_outside_the_view_are_listed_once_each_and_only_when_new() {
        let (seen, _) = outside_builds_after(0);
        let (a, b) = (format!("a-{}", uuid::Uuid::new_v4()), format!("b-{}", uuid::Uuid::new_v4()));
        note_outside_build(&a, "turn-1");
        note_outside_build(&b, "turn-2");
        note_outside_build(&a, "turn-3");
        let (next, new) = outside_builds_after(seen);
        let mine: Vec<_> = new.into_iter().filter(|(id, _)| *id == a || *id == b).collect();
        assert_eq!(mine, [(b.clone(), "turn-2".to_string()), (a.clone(), "turn-3".to_string())]);
        assert!(next >= seen + 3);
        let (_, later) = outside_builds_after(next);
        assert!(!later.iter().any(|(id, _)| *id == a || *id == b));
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
