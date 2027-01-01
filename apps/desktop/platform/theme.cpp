// Theme watching adapted from the Omarchy app scaffold (Omacut, MIT, David
// Heinemeier Hansson).
#include "theme.h"
#include <QColor>
#include <QDir>
#include <QFile>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QStyleHints>
#include <cmath>

namespace {
double luminance(QColor c) {
  auto linear = [](double v) {
    return v <= .04045 ? v / 12.92 : std::pow((v + .055) / 1.055, 2.4);
  };
  return .2126 * linear(c.redF()) + .7152 * linear(c.greenF()) +
         .0722 * linear(c.blueF());
}

double contrast(QColor a, QColor b) {
  double x = luminance(a), y = luminance(b);
  return (std::max(x, y) + .05) / (std::min(x, y) + .05);
}

QVariantMap resolve(const QByteArray &text, const QVariantMap &palettes) {
  QMap<QString, QColor> raw;
  const QRegularExpression pattern(
      R"re(^\s*(\w+)\s*=\s*["']?(#[a-fA-F0-9]{6})["']?\s*(?:#.*)?$)re");
  for (const auto &line : QString::fromUtf8(text).split('\n')) {
    auto match = pattern.match(line);
    if (match.hasMatch())
      raw[match.captured(1)] = QColor(match.captured(2));
  }
  for (auto key : {"background", "dark_background", "lighter_background",
                   "selection", "bright_foreground", "dark_foreground",
                   "accent", "red", "green", "yellow"})
    if (!raw.contains(key))
      return {};

  auto out =
      palettes[luminance(raw["background"]) > .4 ? "light" : "tokyo-night"]
          .toMap();
  auto primary = raw["bright_foreground"];
  auto repair = [&](QColor fg, double minimum) {
    for (int i = 0; i <= 20; ++i) {
      auto mix = [i](int a, int b) { return qRound(a + (b - a) * i / 20.0); };
      QColor candidate(mix(fg.red(), primary.red()),
                       mix(fg.green(), primary.green()),
                       mix(fg.blue(), primary.blue()));
      bool ok = true;
      for (auto key :
           {"background", "dark_background", "lighter_background", "selection"})
        ok &= contrast(candidate, raw[key]) >= minimum;
      if (ok)
        return candidate.name();
    }
    return QString();
  };
  if (repair(primary, 4.5).isEmpty())
    return {};
  out["surface-window"] = raw["background"].name();
  out["surface-sidebar"] = raw["dark_background"].name();
  out["surface-raised"] = raw["lighter_background"].name();
  for (auto key :
       {"selection-quiet", "selection-strong", "divider", "divider-sidebar"})
    out[key] = raw["selection"].name();
  out["text-primary"] = out["selection-on-strong"] = primary.name();
  out["focus"] = out["selection-outline"] = repair(raw["accent"], 3);
  out["text-muted"] = repair(raw["dark_foreground"], 4.5);
  out["control-border"] = repair(raw["dark_foreground"], 3);
  out["accent-text"] = repair(raw["accent"], 4.5);
  out["accent-fill"] = raw["accent"].name();
  out["accent-on-fill"] =
      contrast(raw["accent"], Qt::white) > contrast(raw["accent"], Qt::black)
          ? QColor(Qt::white).name()
          : QColor(Qt::black).name();
  // Named account and label colors keep their hue but must stay visible on
  // surfaces the design palettes never saw.
  for (auto it = out.begin(); it != out.end(); ++it)
    if (it.key().startsWith("hue-"))
      it.value() = repair(QColor(it.value().toString()), 3);
  out["status-success"] = repair(raw["green"], 4.5);
  out["status-warning"] = repair(raw["yellow"], 4.5);
  out["status-danger"] = repair(raw["red"], 4.5);
  return out;
}
} // namespace

Theme::Theme(QString directory)
    : root(directory.isEmpty()
               ? QDir::homePath() + "/.local/state/omarchy/current"
               : directory) {
  QFile file(":/assets.json");
  if (!file.open(QIODevice::ReadOnly))
    qFatal("Missing design resources");
  data = QJsonDocument::fromJson(file.readAll()).object().toVariantMap();
  data["mono"] = QFontDatabase::systemFont(QFontDatabase::FixedFont).family();
  debounce.setSingleShot(true);
  debounce.setInterval(80);
  connect(&watcher, &QFileSystemWatcher::directoryChanged, this,
          [this] { debounce.start(); });
  connect(&watcher, &QFileSystemWatcher::fileChanged, this,
          [this] { debounce.start(); });
  connect(&debounce, &QTimer::timeout, this, &Theme::reload);
  connect(qGuiApp->styleHints(), &QStyleHints::colorSchemeChanged, this,
          &Theme::reload);
  setChoice(qEnvironmentVariable("PLUNDER_THEME", "system"));
}

void Theme::setChoice(QString name) {
  // The startup default follows Omarchy when present. An explicit OS
  // preference keeps following the OS even if a live theme appears later.
  const bool available = data["palettes"].toMap().contains(name) ||
                         name == "os" || (name == "omarchy" && !live.isEmpty());
  selected = available ? name : "system";
  reload();
}

QString Theme::systemPalette() const {
  return qGuiApp->styleHints()->colorScheme() == Qt::ColorScheme::Dark
             ? "mac-dark"
             : "light";
}

QIcon Theme::notificationIcon() const {
#ifdef Q_OS_LINUX
  // The shell paints the notification, even when the window uses a fixed theme.
  const auto scheme = qGuiApp->styleHints()->colorScheme();
  if (live.isEmpty() && scheme == Qt::ColorScheme::Unknown)
    return QGuiApplication::windowIcon();
  const bool dark = live.isEmpty()
      ? scheme == Qt::ColorScheme::Dark
      : luminance(QColor(live.value("surface-window").toString())) < .2;
  return QIcon(dark ? ":/brand/ship-reverse.png" : ":/brand/ship.png");
#else
  return QGuiApplication::windowIcon();
#endif
}

void Theme::reload() {
  auto palettes = data["palettes"].toMap();
  if (!watcher.files().isEmpty())
    watcher.removePaths(watcher.files());
  if (!watcher.directories().isEmpty())
    watcher.removePaths(watcher.directories());
  auto path = root + "/theme/colors.toml";
  QDir ancestor(root);
  while (!ancestor.exists())
    ancestor = QFileInfo(ancestor.absolutePath()).absoluteDir();
  watcher.addPath(ancestor.absolutePath());
  if (QFileInfo::exists(root + "/theme"))
    watcher.addPath(root + "/theme");
  QFile file(path);
  if (file.open(QIODevice::ReadOnly)) {
    watcher.addPath(path);
    auto next = resolve(file.readAll(), palettes);
    if (!next.isEmpty())
      live = next;
  }
  if (palettes.contains(selected))
    palette = palettes[selected].toMap();
  else if ((selected == "system" || selected == "omarchy") && !live.isEmpty())
    palette = live;
  else
    palette = palettes[systemPalette()].toMap();
  // Keep the shared light palette intact for Linux and classic windows.
  if (QGuiApplication::platformName() == "cocoa") {
    const bool light = palette == palettes["light"].toMap();
    if (light || palette == palettes["mac-dark"].toMap()) {
      palette["mail-sidebar"] = light ? "#f3f3f5" : "#252528";
      palette["mail-selection"] = light ? "#dfe5ed" : "#414751";
      palette["mail-inactive"] = light ? "#e6e6e8" : "#363639";
      palette["mail-divider"] = light ? "#d9d9dc" : "#39393d";
    }
  }
  emit changed();
}
