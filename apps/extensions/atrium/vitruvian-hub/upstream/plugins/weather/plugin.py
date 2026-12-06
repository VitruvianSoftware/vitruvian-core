from datetime import datetime, timezone

from dashhub import i18n
from dashhub.api import Plugin, field

GEOCODE = "https://geocoding-api.open-meteo.com/v1/search"
FORECAST = "https://api.open-meteo.com/v1/forecast"
AIR = "https://air-quality-api.open-meteo.com/v1/air-quality"
CURRENT = (
    "temperature_2m,apparent_temperature,weather_code,is_day,relative_humidity_2m,dew_point_2m,precipitation,cloud_cover,"
    "pressure_msl,wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,uv_index"
)
HOURLY = "temperature_2m,weather_code,is_day,precipitation_probability,precipitation"
DAILY = (
    "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,uv_index_max,"
    "wind_speed_10m_max,sunrise,sunset,daylight_duration"
)
POLLEN = ("alder", "birch", "grass", "mugwort", "olive", "ragweed")
AIR_CURRENT = "european_aqi,us_aqi,pm2_5,pm10,ozone,nitrogen_dioxide," + ",".join(
    f"{k}_pollen" for k in POLLEN
)
CODES = [
    ((0,), "weather.clear_sky", "sun"),
    ((1, 2), "weather.partly_cloudy", "cloud-sun"),
    ((3,), "weather.overcast", "cloud"),
    ((45, 48), "weather.fog", "fog"),
    ((51, 53, 55, 56, 57), "weather.drizzle", "rain"),
    ((61, 63, 65, 66, 67, 80, 81, 82), "weather.rain", "rain"),
    ((71, 73, 75, 77, 85, 86), "weather.snow", "snow"),
    ((95, 96, 99), "weather.thunderstorm", "bolt"),
]
METRICS = [
    ["feels", "weather.feels_like"],
    ["humidity", "weather.humidity"],
    ["wind", "weather.wind"],
    ["gusts", "weather.gusts"],
    ["pressure", "weather.pressure"],
    ["uv", "weather.uv_index"],
    ["visibility", "weather.visibility"],
    ["dew", "weather.dew_point"],
    ["clouds", "weather.cloud_cover"],
    ["precip", "weather.precipitation"],
]
EXPAND = field("expand", "weather.open_the_forecast_on_tap", kind="bool", default=True)


def widget(type, label, icon, w, h, *fields):
    return dict(
        type=f"weather.{type}",
        may=[],
        label=label,
        icon=icon,
        w=w,
        h=h,
        fields=[*fields, EXPAND],
    )


class Weather(Plugin):
    id = "weather"
    name = "weather.weather"
    icon = "cloud-sun"
    description = "weather.temperature_and_conditions_for_your_city"
    interval = 900
    settings = [
        field(
            "city",
            "weather.city",
            default="Paris",
            quick=True,
            help="weather.example_lyon_the_name_is_sent",
        ),
        field(
            "unit",
            "weather.unit",
            kind="select",
            default="celsius",
            quick=True,
            choices=[
                ["celsius", "weather.celsius"],
                ["fahrenheit", "weather.fahrenheit"],
            ],
        ),
    ]
    widgets = [
        widget("now", "weather.weather", "cloud-sun", 4, 2),
        widget(
            "hours",
            "weather.next_hours",
            "clock",
            8,
            2,
            field("rain", "weather.show_the_chance_of_rain", kind="bool", default=True),
        ),
        widget("days", "weather.week", "list", 4, 4),
        widget(
            "details",
            "weather.details",
            "thermometer",
            4,
            4,
            field(
                "metrics",
                "weather.shown",
                kind="multi",
                default=["feels", "humidity", "wind", "uv", "pressure", "visibility"],
                choices=METRICS,
            ),
        ),
        widget("wind", "weather.wind", "windy", 2, 2),
        widget("sun", "weather.sunrise_and_sunset", "sun", 4, 2),
        widget("moon", "weather.moon", "moon", 2, 2),
        widget("rain", "weather.rain_soon", "rain", 4, 2),
        widget(
            "air",
            "weather.air_quality",
            "leaf",
            4,
            2,
            field(
                "index",
                "weather.index",
                kind="select",
                default="eu",
                choices=[["eu", "weather.european_index"], ["us", "weather.us_index"]],
            ),
            field("pollen", "weather.show_pollen", kind="bool", default=True),
        ),
        widget("place", "weather.location", "map-pin", 4, 2),
    ]

    async def start(self):
        self.place = None

    async def configure(self):
        self.place = None

    def status(self):
        if not (self.config.get("city") or "").strip():
            return self.t("weather.enter_a_city_to_turn_on")
        return self.t("weather.error_error", error=self.error) if self.error else None

    async def poll(self):
        city = (self.config.get("city") or "").strip()
        if not city:
            return {}
        lang = i18n.current()
        if self.place is None or self.place.get("lang") != lang:
            async with self.http.get(
                GEOCODE, params={"name": city, "count": 1, "language": lang}
            ) as r:
                results = (await r.json()).get("results") or []
            if not results:
                raise RuntimeError(self.t("weather.city_not_found_city", city=city))
            self.place = {**results[0], "lang": lang}
        imperial = self.config.get("unit") == "fahrenheit"
        where = {
            "latitude": self.place["latitude"],
            "longitude": self.place["longitude"],
            "timezone": "auto",
        }
        params = {
            **where,
            "forecast_hours": 24,
            "forecast_days": 7,
            "forecast_minutely_15": 8,
            "current": CURRENT,
            "hourly": HOURLY,
            "daily": DAILY,
            "minutely_15": "precipitation",
            "temperature_unit": "fahrenheit" if imperial else "celsius",
            "wind_speed_unit": "mph" if imperial else "kmh",
            "precipitation_unit": "inch" if imperial else "mm",
        }
        async with self.http.get(FORECAST, params=params) as r:
            data = await r.json()
        try:
            async with self.http.get(
                AIR, params={**where, "current": AIR_CURRENT}
            ) as r:
                air = (await r.json()).get("current")
        except Exception:
            air = None
        return shape(data, air, self.place, imperial, self.t)


def look(t, code, is_day=True):
    label, icon = next(
        ((l, i) for codes, l, i in CODES if code in codes), ("", "cloud")
    )
    return t(label), ("moon" if icon in ("sun", "cloud-sun") and not is_day else icon)


def num(value, digits=0):
    return None if value is None else round(value, digits) if digits else round(value)


def stamp(iso, offset):
    return (
        int(datetime.fromisoformat(iso).replace(tzinfo=timezone.utc).timestamp())
        - offset
        if iso
        else None
    )


def shape(data, air, place, imperial, t):
    now, day = data["current"], data["daily"]
    offset = data.get("utc_offset_seconds") or 0
    count = len(day.get("time", []))
    column = lambda key: day.get(key) or [None] * count
    hourly = data.get("hourly") or {}
    hour_count = len(hourly.get("time", []))
    hours = [
        {
            "time": at[11:16],
            "temp": round(temp),
            "icon": look(t, code, lit)[1],
            "rain": rain,
            "mm": num(mm, 1),
        }
        for at, temp, code, lit, rain, mm in zip(
            hourly.get("time", []),
            hourly.get("temperature_2m", []),
            hourly.get("weather_code", []),
            hourly.get("is_day", []),
            hourly.get("precipitation_probability") or [None] * hour_count,
            hourly.get("precipitation") or [None] * hour_count,
        )
    ]
    days = [
        {
            "date": d,
            "high": round(hi),
            "low": round(lo),
            "icon": look(t, code)[1],
            "condition": look(t, code)[0],
            "rain": rain,
            "mm": num(mm, 1),
            "uv": num(uv, 1),
            "wind": num(wind),
            "rise": (rise or "")[11:16],
            "set": (down or "")[11:16],
        }
        for d, code, hi, lo, rain, mm, uv, wind, rise, down in zip(
            day.get("time", []),
            day.get("weather_code", []),
            day["temperature_2m_max"],
            day["temperature_2m_min"],
            column("precipitation_probability_max"),
            column("precipitation_sum"),
            column("uv_index_max"),
            column("wind_speed_10m_max"),
            column("sunrise"),
            column("sunset"),
        )
    ]
    minutely = data.get("minutely_15") or {}
    label, icon = look(t, now["weather_code"], now["is_day"])
    visibility = now.get("visibility")
    elevation = (
        data.get("elevation")
        if data.get("elevation") is not None
        else place.get("elevation")
    )
    pollen = {k: num((air or {}).get(f"{k}_pollen"), 1) for k in POLLEN}
    return {
        "hours": hours,
        "days": days,
        "city": place["name"],
        "temp": round(now["temperature_2m"]),
        "feels": round(now["apparent_temperature"]),
        "condition": label,
        "icon": icon,
        "high": round(day["temperature_2m_max"][0]),
        "low": round(day["temperature_2m_min"][0]),
        "is_day": bool(now["is_day"]),
        "humidity": num(now.get("relative_humidity_2m")),
        "dew": num(now.get("dew_point_2m")),
        "clouds": num(now.get("cloud_cover")),
        "pressure": num(now.get("pressure_msl")),
        "wind": num(now.get("wind_speed_10m")),
        "wind_dir": num(now.get("wind_direction_10m")),
        "gusts": num(now.get("wind_gusts_10m")),
        "uv": num(now.get("uv_index"), 1),
        "precip": num(now.get("precipitation"), 1),
        "visibility": None
        if visibility is None
        else num(visibility / (1609.34 if imperial else 1000), 1),
        "units": {
            "wind": "mph" if imperial else "km/h",
            "rain": "in" if imperial else "mm",
            "distance": "mi" if imperial else "km",
            "height": "ft" if imperial else "m",
        },
        "sky": {
            "rise": stamp(column("sunrise")[0], offset),
            "set": stamp(column("sunset")[0], offset),
            "next_rise": stamp(column("sunrise")[1], offset) if count > 1 else None,
            "daylight": num(column("daylight_duration")[0]),
        },
        "soon": [
            {"time": at[11:16], "mm": num(mm or 0, 2)}
            for at, mm in zip(
                minutely.get("time", []), minutely.get("precipitation", [])
            )
        ],
        "air": None
        if not air or air.get("european_aqi") is None
        else {
            "eu": num(air.get("european_aqi")),
            "us": num(air.get("us_aqi")),
            "pm2_5": num(air.get("pm2_5"), 1),
            "pm10": num(air.get("pm10"), 1),
            "ozone": num(air.get("ozone")),
            "no2": num(air.get("nitrogen_dioxide")),
            "pollen": {k: v for k, v in pollen.items() if v is not None},
        },
        "place": {
            "name": place["name"],
            "region": place.get("admin1") or "",
            "country": place.get("country") or "",
            "code": (place.get("country_code") or "").upper(),
            "lat": num(place.get("latitude"), 3),
            "lon": num(place.get("longitude"), 3),
            "elevation": None
            if elevation is None
            else num(elevation * (3.28084 if imperial else 1)),
            "timezone": data.get("timezone") or place.get("timezone") or "",
            "offset": offset,
            "population": place.get("population"),
        },
    }
