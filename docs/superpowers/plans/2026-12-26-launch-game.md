# Launch game implementation plan

**Goal** Start games from their saved page and let Steam apply current Gamescope options on each launch.

**Architecture** Share validated Gamescope arguments between static text, a read-only Linux subcommand and direct launches. Keep process ownership in the launch service and interaction state in the GPUI model.

1. Add tests/launch.rs with fake commands and isolated configuration. Verify argument preservation and profile reload with cargo test --locked --test launch. Implement launch dispatch in main.rs and src/launch.rs and extract argument construction in backend/gamescope.rs.
2. Extend domain/profile.rs with optional standalone target and argument vector. Test serialization, working directory, Steam priority and direct execution. Add model save ordering, child completion and cooldown handling.
3. Add picker and argument editing in ui/add_game.rs and ui/editor.rs. Test game-page actions and copied options on the fake screen. Update README and Linux setup instructions.
4. Run formatting, all-target Linux tests and strict Clippy on Linux and Windows. Record remaining manual checks.
