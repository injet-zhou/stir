use super::*;

// Opt in on a machine with an interactive Windows session. The windows
// remain hidden, there is no tray registration and no profile is touched.
#[test]
#[ignore]
fn native_composition() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as _,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;
        let (shell, mut layer) = Shell::new(Some(proc), "")?;
        let flags = GetWindowLongW(layer.glass, GWL_EXSTYLE) as u32;
        let required = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST).0;
        assert_eq!(flags & required, required);
        let (sample, screen) = Sense::default().sample(GetTickCount64(), &Default::default());
        println!(
            "screen {screen:?}, quiet {}, state {:?}",
            sample.quiet,
            SHQueryUserNotificationState().map(|s| s.0)
        );
        for screen in [
            screen,
            fog::Screen {
                x: -1920,
                y: 120,
                width: 1920,
                height: 1080,
                scale: 1.25,
            },
        ] {
            layer.screen = screen;
            layer.start()?;
            let f = layer.fog.as_mut().unwrap();
            println!("blur {} software {}", f.blur, f.software);
            // Use the scheduler's actual rest intensity rather than the preview
            // curve. The test renderer checks alpha on both generated surfaces.
            let mut engine = Engine::default();
            let r = stir_core::Rhythm::default();
            engine.tick(r, stir_core::Sample::default());
            engine.tick(
                r,
                stir_core::Sample {
                    now: r.rest,
                    ..Default::default()
                },
            );
            let overdue = r.rest + 5 * MINUTE;
            assert_eq!(engine.due, Some(stir_core::Kind::Rest));
            assert!(engine.fog(overdue) > 0.9);
            f.draw(overdue, 300., engine.fog(overdue), 2)?;
            for i in 0..3 {
                f.trail = Default::default();
                f.draw(2000, 1.2, 0.94, i)?;
                f.trail
                    .push([5., screen.height as f32 / 2. / screen.scale], 2000, true);
                f.draw(2000, 1.2, 0.94, i)?;
                f.draw(18_001, 17.2, 0.94, i)?;
            }
            // Exercise a full gesture over the generated edge on a hidden
            // surface. Include a final blocking read so commands have finished.
            for i in 0..40 {
                f.trail.push([15., 20. + 7. * i as f32], 20_000, i == 0);
            }
            let start = std::time::Instant::now();
            for i in 0..60 {
                f.draw(20_000 + 16 * i, i as f32 * 0.016, 0.88, 0)?;
            }
            f.draw(37_000, 17., 0.94, 0)?;
            println!(
                "{}x{}: 60 hidden stroke frames + final readback in {:?}",
                screen.width,
                screen.height,
                start.elapsed()
            );
            layer.reset();
        }
        for w in [layer.glass, layer.strip, layer.grip, shell.win] {
            DestroyWindow(w)?;
        }
        Ok(())
    }
}
