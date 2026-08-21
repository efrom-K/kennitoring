# Kennitoring High-Contrast Core
UPDATE_INTERVAL = 1
HISTORY_LIMIT = 60   # Настройка под минутную историю

# Docker Stats Polling (дорогие вызовы — опрашиваем реже, чем системные метрики)
CONTAINER_REFRESH_INTERVAL = 5   # секунд между опросами docker stats
CONTAINER_STATS_WORKERS = 4      # лимит параллельных stats-запросов, чтобы не грузить dockerd всплеском

# Network Filters
IGNORE_NET_PREFIXES = ('veth', 'br-', 'docker', 'lo', 'sit', 'tun')

# High-Contrast Monochrome Palette
BG_COLOR = "#1F1F1F"
TEXT_COLOR = "#FFFFFF"
ACCENT_COLOR = "#00FF00" 
BORDER_COLOR = "#30363D"