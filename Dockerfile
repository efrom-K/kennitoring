# Закреплено по digest, а не по тегу: если образ уже есть в локальном кеше,
# сборка берёт его целиком офлайн, без обращения к registry за метаданными
# (тег mutable и требует HEAD-запроса на каждый build; digest — нет)
FROM python:3.11-slim@sha256:9c900dea9e8fb7e16277c179b555cc72d29a352dbc33cff48ad5a0412fd5bfc7

WORKDIR /app

# dmidecode нужен только для чтения типа/частоты RAM из DMI-таблиц хоста
# (psutil/procfs этого не дают) — сам по себе лёгкий, без тяжёлых зависимостей
RUN apt-get update && apt-get install -y --no-install-recommends dmidecode \
    && rm -rf /var/lib/apt/lists/*

COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

COPY . .

# Возвращаем твой порт 8050
EXPOSE 8050

# Явно указываем порт в команде запуска
CMD ["python", "-m", "streamlit", "run", "app.py", "--server.port=8050", "--server.address=0.0.0.0"]