BIN_NAME  := asuspowertray
BIN_PATH  := target/release/$(BIN_NAME)

PREFIX ?= /usr/local

all: $(BIN_PATH)

$(BIN_PATH):
	cargo build --release

.PHONY: $(BIN_PATH) install uninstall autostart unautostart clean

install: $(BIN_PATH)
	sudo install -Dm755 $(BIN_PATH)      $(DESTDIR)$(PREFIX)/bin/$(BIN_NAME)
	sudo install -Dm644 assets/asuspowertray.png \
		$(DESTDIR)$(PREFIX)/share/icons/hicolor/512x512/apps/$(BIN_NAME).png
	sudo install -Dm644 assets/fire.png \
		$(DESTDIR)$(PREFIX)/share/icons/hicolor/512x512/apps/$(BIN_NAME)-fire.png
	sudo install -Dm644 asuspowertray.desktop \
		$(DESTDIR)$(PREFIX)/share/applications/$(BIN_NAME).desktop
	sudo update-desktop-database $(DESTDIR)$(PREFIX)/share/applications 2>/dev/null || true
	sudo update-icon-caches $(DESTDIR)$(PREFIX)/share/icons 2>/dev/null || true

uninstall:
	sudo rm -f $(DESTDIR)$(PREFIX)/bin/$(BIN_NAME)
	sudo rm -f $(DESTDIR)$(PREFIX)/share/icons/hicolor/512x512/apps/$(BIN_NAME).png
	sudo rm -f $(DESTDIR)$(PREFIX)/share/icons/hicolor/512x512/apps/$(BIN_NAME)-fire.png
	sudo rm -f $(DESTDIR)$(PREFIX)/share/applications/$(BIN_NAME).desktop

# Opt-in autostart: symlink the installed .desktop entry into the user's
# autostart dir. `make install` must have been run first.
# Remove the symlink (or `make unautostart`) to stop autostarting.
autostart:
	mkdir -p $(HOME)/.config/autostart
	ln -sf $(PREFIX)/share/applications/$(BIN_NAME).desktop \
		$(HOME)/.config/autostart/$(BIN_NAME).desktop

unautostart:
	rm -f $(HOME)/.config/autostart/$(BIN_NAME).desktop

clean:
	cargo clean

space:
	@echo '-->' Before:
	@du -hs target/
	cd target/ && find -depth -mindepth 2 -type d -exec 'rm' '-rf' '{}' ';'
	@echo '-->' After:
	@du -hs target/
