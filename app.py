import streamlit as st
import pandas as pd
from engine import MonitorEngine
import styles
import config

st.set_page_config(page_title="Kennitoring", layout="wide", initial_sidebar_state="collapsed")
styles.apply_styles()

if 'engine' not in st.session_state:
    st.session_state.engine = MonitorEngine()

engine = st.session_state.engine


# Функция для отрисовки шкалы в стиле htop
def render_bar(label, percent, info="", width=30):
    filled = int((percent / 100) * width)
    bar = f"{'|' * filled}{'.' * (width - filled)}"
    return f"**{label}** `[ {bar} ]` **{percent:.0f}%** {info}"


def render_container_table(containers):
    if not containers:
        st.caption("No containers found / Docker unavailable")
        return

    # Ссылка строится от хоста, которым сейчас пользуется браузер (LAN IP,
    # tailscale-адрес, домен — не важно), чтобы порт открывался тем же путём,
    # каким открыт сам дашборд.
    host = st.context.headers.get("Host", "localhost").split(":")[0]

    def _port_to_url(port_str):
        if port_str == "-":
            return ""
        first_port = port_str.split(",")[0].strip()
        return f"http://{host}:{first_port}"

    df = pd.DataFrame(containers)
    df["alive"] = df["status"].apply(lambda s: "●" if s == "running" else "○")
    df["url"] = df["port"].apply(_port_to_url)
    df = df[["alive", "name", "url", "cpu_percent", "ram_percent", "ram_mb"]]

    def _dot_style(val):
        color = config.ACCENT_COLOR if val == "●" else "#555555"
        return f"color: {color}; font-size: 1.1rem;"

    st.dataframe(
        df.style.map(_dot_style, subset=["alive"]),
        width="stretch",
        hide_index=True,
        column_config={
            "alive": st.column_config.TextColumn(" ", width="small"),
            "name": st.column_config.TextColumn("Container"),
            "url": st.column_config.LinkColumn("Port", display_text=r"https?://[^:/]+:(\d+)", width="small"),
            "cpu_percent": st.column_config.ProgressColumn("CPU", format="%.1f%%", min_value=0, max_value=100),
            "ram_percent": st.column_config.ProgressColumn("RAM %", format="%.1f%%", min_value=0, max_value=100),
            "ram_mb": st.column_config.NumberColumn("RAM (MB)", format="%d MB"),
        },
    )


st.title("KENNITORING NODE")
st.divider()

# get_container_details() на холодном кеше блокирующе опрашивает docker
# stats() по всем контейнерам (несколько секунд). Прогреваем его здесь, ДО
# того как фрагменты начнут тикать — иначе, если в этот момент уже тикает
# быстрый фрагмент (каждую 1с), у контейнерной таблицы насовсем пропадает
# сам dataframe-виджет (заголовок "CONTAINERS (N)" остаётся, таблица под
# ним — нет). Проверено на реальном деплое: docker exec + Playwright.
if 'containers_warmed' not in st.session_state:
    engine.get_container_details()
    st.session_state.containers_warmed = True


# Важно: каждый фрагмент строит СВОЙ DOM целиком, с нуля, при каждом тике —
# включая свои st.columns()/st.container(). Раньше колонки/боксы создавались
# ОДИН раз снаружи, а фрагменты писали в них через "with box:" — при
# периодическом run_every-тике Streamlit не обновлял такой внешний контейнер
# на месте, а ДОБАВЛЯЛ новый набор виджетов поверх старого (DOM рос на
# сотни узлов в секунду) — это и было причиной мигания и "зависших" цифр.
def render_system_and_storage():
    m = engine.get_system_metrics()
    col_l, col_r = st.columns(2, gap="large")

    with col_l:
        with st.container(border=True):
            st.markdown("**SYSTEM RESOURCES**")
            st.caption(f"HW: INTEL NUC6 J3455 · UPTIME {m['uptime']}H · TEMP {int(m['temp'])}°C")
            st.write(render_bar("CPU", m['cpu']), unsafe_allow_html=True)
            ram_info = f"({m['ram_used']:.2f}G / {m['ram_total']:.2f}G)"
            st.write(render_bar("MEM", m['ram'], ram_info), unsafe_allow_html=True)

        with st.container(border=True):
            st.markdown("**NETWORK I/O**")
            if m['net']:
                net_data = [{"NIC": n, "TX": f"{s.bytes_sent/1024**2:.1f}M", "RX": f"{s.bytes_recv/1024**2:.1f}M"} for n, s in m['net'].items()]
                st.dataframe(pd.DataFrame(net_data), width="stretch", hide_index=True)
            else:
                st.caption("No active network interfaces")

    with col_r:
        with st.container(border=True):
            st.markdown("**STORAGE**")
            if m['disks']:
                for dev, usage in m['disks'].items():
                    dev_label = dev.rsplit('/', 1)[-1]
                    st.write(render_bar(f"DSK {dev_label}", usage.percent), unsafe_allow_html=True)
            else:
                st.caption("No disks detected")


def render_containers():
    containers = engine.get_container_details()
    with st.container(border=True):
        st.markdown(f"**CONTAINERS ({len(containers)})**")
        render_container_table(containers)


live = st.sidebar.checkbox('Live Update', value=True)
st.fragment(render_system_and_storage, run_every=config.UPDATE_INTERVAL if live else None)()
st.fragment(render_containers, run_every=config.CONTAINER_REFRESH_INTERVAL if live else None)()
