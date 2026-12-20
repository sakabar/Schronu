use super::load_refresh_tests::{list_response, session_state};
use super::*;
use crate::app::effect_dispatcher::apply_response;
use crate::client::state::ListMode;

#[test]
fn 一覧とrhoの日付選択は表示tabを維持して共有し範囲外でrhoを取得しない() {
    let storage = MemoryStorage::default();
    let mut client = ComponentOrchestrator::new();
    let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
        panic!("expected bootstrap");
    };
    client.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id,
            result: Ok(load_snapshot(1_000)),
        },
    );

    for (tab, date, in_range) in [
        (ActiveTab::List, "2026-10-24", true),
        (ActiveTab::List, "2026-10-25", false),
        (ActiveTab::Load, "2026-09-26", true),
    ] {
        assert_eq!(
            client.action(&storage, 1_000, ComponentAction::SwitchTab(tab)),
            ClientEffect::None
        );
        let list = client.action(
            &storage,
            1_000,
            if tab == ActiveTab::Load {
                ComponentAction::SelectRhoDate(date.parse().unwrap())
            } else {
                ComponentAction::SelectDate(date.to_owned())
            },
        );
        let state = client.state().unwrap();
        assert_eq!(state.active_tab(), tab);
        assert_eq!(state.selected_logical_date(), Some(date));
        assert_eq!(state.rho_view().unwrap().day.to_string(), date);
        if tab == ActiveTab::Load {
            assert_eq!(client.date_input().text(), "2026/9/26");
        }
        let load = client.apply_response(&storage, list_response(list, false));
        let ClientEffect::LoadBand { request_id } = load else {
            panic!("expected load")
        };
        let response = || ClientResponse::LoadBand {
            request_id,
            result: Ok(WebSuccess {
                snapshot: load_snapshot(1_300),
                data: load_data(Vec::new()),
            }),
        };
        let rho = client.apply_response(&storage, response());
        if in_range {
            let ClientEffect::RhoHistory { request, .. } = rho else {
                panic!("expected rho history");
            };
            assert_eq!(request.logical_date, date);
        } else {
            assert_eq!(rho, ClientEffect::None);
        }
        assert_eq!(
            client.apply_response(&storage, response()),
            ClientEffect::None
        );
    }
}

#[test]
fn 手動更新はactive一覧から始まり途中失敗後もrhoを取得して先行失敗を保つ() {
    for mode in [ListMode::Scheduled, ListMode::Completed] {
        let storage = MemoryStorage::default();
        let mut state = session_state(&storage);
        state.switch_list_mode(mode);
        let list =
            reduce_component_action_at(&mut state, &storage, 1_000, ComponentAction::RefreshLoad);
        assert!(match mode {
            ListMode::Scheduled => matches!(list, ClientEffect::ListTasks { .. }),
            ListMode::Completed => matches!(list, ClientEffect::ListCompletedTasks { .. }),
        });
        let ClientEffect::LoadBand { request_id } =
            apply_response(&mut state, &storage, list_response(list, true), false)
        else {
            panic!("expected load")
        };
        let error = state.display_error().cloned().unwrap();
        let ClientEffect::RhoHistory {
            request_id,
            request,
        } = apply_response(
            &mut state,
            &storage,
            ClientResponse::LoadBand {
                request_id,
                result: Err(ServerFailure::Transport("load failure".to_owned())),
            },
            false,
        )
        else {
            panic!("expected rho history")
        };
        assert_eq!(request.logical_date, "2026-09-27");
        assert_eq!(state.display_error(), Some(&error));
        let report = schronu_shared::rho::RhoHistory {
            start: 0,
            end: 60,
            observed: 0,
            today: true,
            last_selectable_date: "2026-10-24".to_owned(),
            reservations: None,
            forecast: Vec::new(),
            tasks: Default::default(),
            completed: Vec::new(),
            one: 1,
            repeat: 0,
            unfinished_count: 1,
            free_minutes: vec![true],
        };
        apply_response(
            &mut state,
            &storage,
            ClientResponse::RhoHistory {
                request_id,
                result: Ok(report.clone()),
            },
            false,
        );
        assert_eq!(state.rho_view().unwrap().report, Some(report.clone()));

        let ClientEffect::LoadBand { request_id } = state.request_load_band() else {
            panic!("expected load");
        };
        let ClientEffect::RhoHistory {
            request_id: superseded,
            ..
        } = state.apply_load_band_result(
            request_id,
            Err(ServerFailure::Transport("failure".to_owned())),
        )
        else {
            panic!("expected rho")
        };
        let ClientEffect::LoadBand { request_id } = state.request_load_band() else {
            panic!("expected load");
        };
        let ClientEffect::RhoHistory {
            request_id: latest, ..
        } = state.apply_load_band_result(
            request_id,
            Err(ServerFailure::Transport("failure".to_owned())),
        )
        else {
            panic!("expected rho")
        };
        state.apply_rho_history_result(
            superseded,
            Ok(schronu_shared::rho::RhoHistory {
                one: 999,
                ..report.clone()
            }),
        );
        state.apply_rho_history_result(
            latest,
            Err(ServerFailure::Transport("rho failure".to_owned())),
        );
        let view = state.rho_view().unwrap();
        assert_eq!(view.report, Some(report));
        assert!(view.error.is_some());
        assert_eq!(state.display_error(), Some(&error));
    }
}

#[test]
fn 初回bootstrapの成功失敗とも負荷を背景取得し重複応答を無視する() {
    for fail in [false, true] {
        let storage = MemoryStorage::default();
        let mut client = ComponentOrchestrator::new();
        let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
            panic!("expected bootstrap")
        };
        let response = || ClientResponse::Bootstrap {
            request_id,
            result: if fail {
                Err(ServerFailure::Transport("offline".to_owned()))
            } else {
                Ok(load_snapshot(1_000))
            },
        };
        let load = client.apply_response(&storage, response());
        assert!(matches!(load, ClientEffect::LoadBand { .. }));
        assert!(client.effect_is_background(&load));
        assert_eq!(client.refresh_failed(), fail);
        assert_eq!(
            client.apply_response(&storage, response()),
            ClientEffect::None
        );
        let ClientEffect::LoadBand { request_id } = load else {
            unreachable!()
        };
        let rho = client.apply_response(
            &storage,
            ClientResponse::LoadBand {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: load_snapshot(1_200),
                    data: load_data(Vec::new()),
                }),
            },
        );
        assert!(matches!(rho, ClientEffect::RhoHistory { .. }));
        assert!(client.effect_is_background(&rho));
        assert_eq!(client.refresh_failed(), fail);
        assert_eq!(client.state().unwrap().display_error().is_some(), fail);
    }
}

#[test]
fn 通常一覧の成功失敗とも負荷を一度取得する() {
    for mode in [ListMode::Scheduled, ListMode::Completed] {
        for fail in [false, true] {
            let storage = MemoryStorage::default();
            let mut state = session_state(&storage);
            state.switch_list_mode(mode);
            let list = state.request_active_list("2026-09-27");
            let load = apply_response(
                &mut state,
                &storage,
                list_response(list.clone(), fail),
                false,
            );
            assert!(matches!(load, ClientEffect::LoadBand { .. }));
            assert_eq!(
                apply_response(&mut state, &storage, list_response(list, fail), false),
                ClientEffect::None
            );
        }
    }
}

#[test]
fn 自動セッションは候補ありなし失敗とも負荷を一度取得する() {
    for minutes in [None, Some(30)] {
        for outcome in 0..3 {
            let storage = MemoryStorage::default();
            let mut state = session_state(&storage);
            let ClientEffect::AutoSession { request_id, .. } =
                state.request_auto_session_with_minutes(minutes)
            else {
                panic!("expected auto session")
            };
            let response = || ClientResponse::AutoSession {
                request_id,
                result: if outcome == 2 {
                    Err(ServerFailure::Transport("offline".to_owned()))
                } else {
                    Ok(WebSuccess {
                        snapshot: load_snapshot(1_100),
                        data: (outcome == 0).then(|| task(COMPLETE_ID)),
                    })
                },
            };
            assert!(matches!(
                apply_response(&mut state, &storage, response(), false),
                ClientEffect::LoadBand { .. }
            ));
            assert_eq!(
                apply_response(&mut state, &storage, response(), false),
                ClientEffect::None
            );
        }
    }
}

#[test]
fn 全件取得は最終pageまたは途中失敗後だけ負荷を背景取得する() {
    for fail in [false, true] {
        let storage = MemoryStorage::default();
        let mut client = ComponentOrchestrator::new();
        let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
            panic!("expected bootstrap")
        };
        let initial = client.apply_response(
            &storage,
            ClientResponse::Bootstrap {
                request_id,
                result: Ok(load_snapshot(1_000)),
            },
        );
        if let ClientEffect::LoadBand { request_id } = initial {
            client.apply_response(
                &storage,
                ClientResponse::LoadBand {
                    request_id,
                    result: Ok(WebSuccess {
                        snapshot: load_snapshot(1_000),
                        data: load_data(Vec::new()),
                    }),
                },
            );
        }
        for _ in 0..2 {
            let first = client.action(
                &storage,
                1_000,
                if client.state().unwrap().all_tasks_failure().is_some() {
                    ComponentAction::RetryAllTasks
                } else {
                    ComponentAction::SelectAllTasks
                },
            );
            let ClientEffect::ListAllTasks {
                request_id,
                request,
            } = first
            else {
                panic!("expected first page")
            };
            let next = client.apply_response(
                &storage,
                ClientResponse::ListAllTasks {
                    request_id,
                    request,
                    result: Ok(WebSuccess {
                        snapshot: load_snapshot(1_100),
                        data: crate::AllTaskPage {
                            rows: Vec::new(),
                            next_cursor: Some("next".to_owned()),
                        },
                    }),
                },
            );
            let ClientEffect::ListAllTasks {
                request_id,
                request,
            } = next
            else {
                panic!("expected next page")
            };
            assert!(!client.state().unwrap().band_loading());
            let response = || ClientResponse::ListAllTasks {
                request_id,
                request: request.clone(),
                result: if fail {
                    Err(ServerFailure::Transport("offline".to_owned()))
                } else {
                    Ok(WebSuccess {
                        snapshot: load_snapshot(1_200),
                        data: crate::AllTaskPage {
                            rows: Vec::new(),
                            next_cursor: None,
                        },
                    })
                },
            };
            let load = client.apply_response(&storage, response());
            assert!(matches!(load, ClientEffect::LoadBand { .. }));
            assert!(client.effect_is_background(&load));
            assert_eq!(
                client.apply_response(&storage, response()),
                ClientEffect::None
            );
            let ClientEffect::LoadBand { request_id } = load else {
                unreachable!()
            };
            client.apply_response(
                &storage,
                ClientResponse::LoadBand {
                    request_id,
                    result: Ok(WebSuccess {
                        snapshot: load_snapshot(1_200),
                        data: load_data(Vec::new()),
                    }),
                },
            );
            if !fail {
                break;
            }
        }
    }
}

#[test]
fn 利用者起点の一覧と自動セッションに連動する負荷は全面待機の対象になる() {
    for auto in [false, true] {
        let storage = MemoryStorage::default();
        let mut client = ComponentOrchestrator::new();
        let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
            panic!("expected bootstrap")
        };
        client.apply_response(
            &storage,
            ClientResponse::Bootstrap {
                request_id,
                result: Ok(load_snapshot(1_000)),
            },
        );
        let effect = client.action(
            &storage,
            1_000,
            if auto {
                ComponentAction::AutoSession
            } else {
                ComponentAction::SelectDate("2026-09-27".to_owned())
            },
        );
        let response = if let ClientEffect::AutoSession { request_id, .. } = effect {
            ClientResponse::AutoSession {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: load_snapshot(1_100),
                    data: None,
                }),
            }
        } else {
            list_response(effect, false)
        };
        let load = client.apply_response(&storage, response);
        assert!(matches!(load, ClientEffect::LoadBand { .. }));
        assert!(!client.effect_is_background(&load));
    }
}

#[test]
fn 連動した負荷の成功失敗は先行する読込errorを上書きしない() {
    for source in 0..4 {
        for fail_load in [false, true] {
            let storage = MemoryStorage::default();
            let mut state = session_state(&storage);
            let response = if source == 0 {
                let ClientEffect::Bootstrap { request_id } = state.request_bootstrap() else {
                    panic!("expected bootstrap")
                };
                ClientResponse::Bootstrap {
                    request_id,
                    result: Err(ServerFailure::Transport("offline".to_owned())),
                }
            } else if source >= 2 {
                let mode = if source == 2 {
                    ListMode::Scheduled
                } else {
                    ListMode::Completed
                };
                state.switch_list_mode(mode);
                let list = state.request_active_list("2026-09-27");
                list_response(list, true)
            } else {
                let ClientEffect::AutoSession { request_id, .. } = state.request_auto_session()
                else {
                    panic!("expected auto session")
                };
                ClientResponse::AutoSession {
                    request_id,
                    result: Err(ServerFailure::Transport("offline".to_owned())),
                }
            };
            let ClientEffect::LoadBand { request_id } =
                apply_response(&mut state, &storage, response, false)
            else {
                panic!("expected load")
            };
            let original = state.display_error().cloned();
            apply_response(
                &mut state,
                &storage,
                ClientResponse::LoadBand {
                    request_id,
                    result: if fail_load {
                        Err(ServerFailure::Transport("offline".to_owned()))
                    } else {
                        Ok(WebSuccess {
                            snapshot: load_snapshot(1_300),
                            data: load_data(Vec::new()),
                        })
                    },
                },
                false,
            );
            assert!(original.is_some());
            assert_eq!(state.display_error(), original.as_ref());
            assert_eq!(state.band_error().is_some(), fail_load);
        }
    }
}

#[test]
fn 作成成功後は一覧への遷移と取得に続けて負荷を一度取得する() {
    let storage = MemoryStorage::default();
    let mut client = ComponentOrchestrator::new();
    let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
        panic!("expected bootstrap")
    };
    client.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id,
            result: Ok(load_snapshot(1_000)),
        },
    );
    assert_eq!(
        client.action(
            &storage,
            1_000,
            ComponentAction::SwitchTab(ActiveTab::Create)
        ),
        ClientEffect::None
    );
    client.edit_create_name("contract task".to_owned());
    let ClientEffect::CreateTask { request_id, .. } = client.submit_create_task(&storage, 1_000)
    else {
        panic!("expected creation")
    };
    assert_eq!(
        client.apply_response(
            &storage,
            ClientResponse::CreateTask {
                request_id,
                result: Ok(WebSuccess {
                    snapshot: load_snapshot(1_100),
                    data: CreateTaskResult {
                        task_id: COMPLETE_ID.to_owned(),
                        pending_until_epoch_ms: 2_000
                    },
                })
            }
        ),
        ClientEffect::None
    );
    let list = client.action(&storage, 1_200, ComponentAction::SwitchTab(ActiveTab::List));
    assert!(matches!(list, ClientEffect::ListTasks { .. }));
    let response = || list_response(list.clone(), false);
    let load = client.apply_response(&storage, response());
    assert!(matches!(load, ClientEffect::LoadBand { .. }));
    assert!(!client.effect_is_background(&load));
    assert_eq!(
        client.apply_response(&storage, response()),
        ClientEffect::None
    );
}

#[test]
fn 全件の手動更新は先頭から取得し失敗時に前回結果と背景更新を維持する() {
    let storage = MemoryStorage::default();
    let mut client = ComponentOrchestrator::new();
    let ClientEffect::Bootstrap { request_id } = client.mount(&storage, 1_000) else {
        panic!("expected bootstrap");
    };
    client.apply_response(
        &storage,
        ClientResponse::Bootstrap {
            request_id,
            result: Ok(load_snapshot(1_000)),
        },
    );
    let ClientEffect::ListAllTasks {
        request_id,
        request,
    } = client.action(&storage, 1_000, ComponentAction::SelectAllTasks)
    else {
        panic!("expected all tasks")
    };
    let initial_load = client.apply_response(
        &storage,
        ClientResponse::ListAllTasks {
            request_id,
            request,
            result: Ok(WebSuccess {
                snapshot: load_snapshot(1_100),
                data: crate::AllTaskPage {
                    rows: Vec::new(),
                    next_cursor: None,
                },
            }),
        },
    );

    let refresh = client.action(&storage, 1_100, ComponentAction::RefreshLoad);
    assert!(client.effect_is_background(&refresh));
    let ClientEffect::ListAllTasks {
        request_id,
        request,
    } = refresh
    else {
        panic!("expected all tasks refresh")
    };
    assert_eq!(request.cursor, None);
    let ClientEffect::LoadBand {
        request_id: superseded,
    } = initial_load
    else {
        panic!("expected initial load")
    };
    assert_eq!(
        client.apply_response(
            &storage,
            ClientResponse::LoadBand {
                request_id: superseded,
                result: Err(ServerFailure::Transport("obsolete".to_owned())),
            }
        ),
        ClientEffect::None
    );
    let load = client.apply_response(
        &storage,
        ClientResponse::ListAllTasks {
            request_id,
            request,
            result: Err(ServerFailure::Transport("list failure".to_owned())),
        },
    );
    assert_eq!(client.state().unwrap().all_task_rows(), Some([].as_slice()));
    assert!(client.state().unwrap().all_tasks_failure().is_some());
    assert!(client.effect_is_background(&load));
    let ClientEffect::LoadBand { request_id } = load else {
        panic!("expected load")
    };
    let rho = client.apply_response(
        &storage,
        ClientResponse::LoadBand {
            request_id,
            result: Ok(WebSuccess {
                snapshot: load_snapshot(1_200),
                data: load_data(Vec::new()),
            }),
        },
    );
    assert!(matches!(rho, ClientEffect::RhoHistory { .. }));
    assert!(client.effect_is_background(&rho));
}
