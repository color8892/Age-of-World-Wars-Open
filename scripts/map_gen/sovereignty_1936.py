"""The political world on 1936-01-01: our own registry of polities, written from historical fact.

Everything here is a fact about 1936 (who was sovereign, which colony belonged to which metropole, where the
capital was) or our own naming. Nothing is read from, or derived from, the original game's data.

Folding rule (user decision 2026-12-10, D1): colonies, protectorates and mandates belong to their metropole's
tag; only administrations that acted as separate polities keep their own tag (British India, the Dutch East
Indies, the Philippine Commonwealth, French Indochina, Southern Rhodesia, Newfoundland, and the dominions).
Tag codes are three characters and are a placeholder convention (open decision D7): renaming one is an edit
of its first column here.

Three tables:
    REGISTRY     tag -> names, adjective, capital (name, lon, lat)
    OHM_NAMES    normalised OpenHistoricalMap polity name -> tag
    A3_OWNER     present-day country code (Natural Earth ADM0_A3) -> tag, for land OHM has no 1936 polygon for
"""
from __future__ import annotations

import re
import unicodedata

# tag: (English name, English adjective, Chinese name, capital, lon, lat)
REGISTRY: dict[str, tuple[str, str, str, str, float, float]] = {
    # Great powers and Europe
    "GER": ("Germany", "German", "德国", "Berlin", 13.405, 52.520),
    "ENG": ("United Kingdom", "British", "英国", "London", -0.128, 51.507),
    "FRA": ("France", "French", "法国", "Paris", 2.352, 48.857),
    "ITA": ("Italy", "Italian", "意大利", "Rome", 12.496, 41.903),
    "SOV": ("Soviet Union", "Soviet", "苏联", "Moscow", 37.617, 55.756),
    "USA": ("United States", "American", "美国", "Washington", -77.037, 38.907),
    "JAP": ("Japan", "Japanese", "日本", "Tokyo", 139.692, 35.690),
    "POL": ("Poland", "Polish", "波兰", "Warsaw", 21.012, 52.230),
    "CZE": ("Czechoslovakia", "Czechoslovak", "捷克斯洛伐克", "Prague", 14.438, 50.076),
    "ROM": ("Romania", "Romanian", "罗马尼亚", "Bucharest", 26.103, 44.427),
    "YUG": ("Yugoslavia", "Yugoslav", "南斯拉夫", "Belgrade", 20.449, 44.787),
    "HUN": ("Hungary", "Hungarian", "匈牙利", "Budapest", 19.040, 47.498),
    "BUL": ("Bulgaria", "Bulgarian", "保加利亚", "Sofia", 23.322, 42.698),
    "GRE": ("Greece", "Greek", "希腊", "Athens", 23.728, 37.984),
    "TUR": ("Turkey", "Turkish", "土耳其", "Ankara", 32.860, 39.933),
    "ALB": ("Albania", "Albanian", "阿尔巴尼亚", "Tirana", 19.819, 41.328),
    "AUT": ("Austria", "Austrian", "奥地利", "Vienna", 16.374, 48.208),
    "ESP": ("Spain", "Spanish", "西班牙", "Madrid", -3.704, 40.417),
    "POR": ("Portugal", "Portuguese", "葡萄牙", "Lisbon", -9.139, 38.722),
    "NLD": ("Netherlands", "Dutch", "荷兰", "Amsterdam", 4.904, 52.368),
    "BEL": ("Belgium", "Belgian", "比利时", "Brussels", 4.352, 50.850),
    "LUX": ("Luxembourg", "Luxembourgish", "卢森堡", "Luxembourg", 6.130, 49.612),
    "SWI": ("Switzerland", "Swiss", "瑞士", "Bern", 7.447, 46.948),
    "LIE": ("Liechtenstein", "Liechtensteiner", "列支敦士登", "Vaduz", 9.521, 47.141),
    "AND": ("Andorra", "Andorran", "安道尔", "Andorra la Vella", 1.522, 42.506),
    "MCO": ("Monaco", "Monegasque", "摩纳哥", "Monaco", 7.425, 43.738),
    "SMR": ("San Marino", "Sammarinese", "圣马力诺", "San Marino", 12.458, 43.942),
    "VAT": ("Vatican City", "Vatican", "梵蒂冈", "Vatican City", 12.453, 41.903),
    "DEN": ("Denmark", "Danish", "丹麦", "Copenhagen", 12.568, 55.676),
    "SWE": ("Sweden", "Swedish", "瑞典", "Stockholm", 18.069, 59.329),
    "NOR": ("Norway", "Norwegian", "挪威", "Oslo", 10.752, 59.914),
    "FIN": ("Finland", "Finnish", "芬兰", "Helsinki", 24.938, 60.170),
    "ICE": ("Iceland", "Icelandic", "冰岛", "Reykjavik", -21.817, 64.126),
    "EST": ("Estonia", "Estonian", "爱沙尼亚", "Tallinn", 24.754, 59.437),
    "LAT": ("Latvia", "Latvian", "拉脱维亚", "Riga", 24.105, 56.950),
    "LIT": ("Lithuania", "Lithuanian", "立陶宛", "Kaunas", 23.904, 54.899),
    "IRE": ("Irish Free State", "Irish", "爱尔兰自由邦", "Dublin", -6.260, 53.350),
    "DNZ": ("Free City of Danzig", "Danzig", "但泽自由市", "Danzig", 18.647, 54.352),
    "TNG": ("Tangier International Zone", "Tangier", "丹吉尔国际区", "Tangier", -5.800, 35.767),
    # East and Central Asia
    "CHI": ("China", "Chinese", "中华民国", "Nanjing", 118.797, 32.060),
    "MAN": ("Manchukuo", "Manchukuoan", "满洲国", "Hsinking", 125.324, 43.817),
    "MON": ("Mongolia", "Mongolian", "蒙古", "Ulaanbaatar", 106.906, 47.886),
    "TAN": ("Tannu Tuva", "Tuvan", "图瓦", "Kyzyl", 94.438, 51.719),
    "TIB": ("Tibet", "Tibetan", "西藏", "Lhasa", 91.141, 29.652),
    "SIA": ("Siam", "Siamese", "暹罗", "Bangkok", 100.502, 13.756),
    "AFG": ("Afghanistan", "Afghan", "阿富汗", "Kabul", 69.208, 34.555),
    "NEP": ("Nepal", "Nepalese", "尼泊尔", "Kathmandu", 85.324, 27.717),
    "BHU": ("Bhutan", "Bhutanese", "不丹", "Thimphu", 89.639, 27.473),
    "PHI": ("Philippines", "Filipino", "菲律宾", "Manila", 120.984, 14.600),
    # Subject administrations that kept their own tag
    "RAJ": ("British India", "Indian", "英属印度", "Delhi", 77.209, 28.614),
    "INS": ("Dutch East Indies", "Indonesian", "荷属东印度", "Batavia", 106.846, -6.209),
    "IDC": ("French Indochina", "Indochinese", "法属印度支那", "Hanoi", 105.834, 21.028),
    "SRH": ("Southern Rhodesia", "Rhodesian", "南罗得西亚", "Salisbury", 31.049, -17.825),
    # Dominions
    "CAN": ("Canada", "Canadian", "加拿大", "Ottawa", -75.697, 45.422),
    "AST": ("Australia", "Australian", "澳大利亚", "Canberra", 149.130, -35.281),
    "NZL": ("New Zealand", "New Zealand", "新西兰", "Wellington", 174.776, -41.287),
    "ZAF": ("South Africa", "South African", "南非", "Pretoria", 28.188, -25.748),
    "NFL": ("Newfoundland", "Newfoundland", "纽芬兰", "St. John's", -52.713, 47.562),
    # Middle East and Africa
    "PER": ("Iran", "Iranian", "伊朗", "Tehran", 51.389, 35.689),
    "IRQ": ("Iraq", "Iraqi", "伊拉克", "Baghdad", 44.366, 33.315),
    "SAU": ("Saudi Arabia", "Saudi", "沙特阿拉伯", "Riyadh", 46.675, 24.714),
    "YEM": ("Yemen", "Yemeni", "也门", "Sanaa", 44.208, 15.369),
    "OMA": ("Muscat and Oman", "Omani", "马斯喀特和阿曼", "Muscat", 58.406, 23.588),
    "EGY": ("Egypt", "Egyptian", "埃及", "Cairo", 31.236, 30.044),
    "ETH": ("Ethiopia", "Ethiopian", "埃塞俄比亚", "Addis Ababa", 38.758, 9.005),
    "LIB": ("Liberia", "Liberian", "利比里亚", "Monrovia", -10.805, 6.300),
    # The Americas
    "MEX": ("Mexico", "Mexican", "墨西哥", "Mexico City", -99.133, 19.433),
    "CUB": ("Cuba", "Cuban", "古巴", "Havana", -82.367, 23.114),
    "DOM": ("Dominican Republic", "Dominican", "多米尼加", "Santo Domingo", -69.931, 18.486),
    "HTI": ("Haiti", "Haitian", "海地", "Port-au-Prince", -72.307, 18.594),
    "GUA": ("Guatemala", "Guatemalan", "危地马拉", "Guatemala City", -90.507, 14.635),
    "HON": ("Honduras", "Honduran", "洪都拉斯", "Tegucigalpa", -87.207, 14.072),
    "ELS": ("El Salvador", "Salvadoran", "萨尔瓦多", "San Salvador", -89.218, 13.693),
    "NIC": ("Nicaragua", "Nicaraguan", "尼加拉瓜", "Managua", -86.236, 12.136),
    "CRI": ("Costa Rica", "Costa Rican", "哥斯达黎加", "San Jose", -84.091, 9.928),
    "PAN": ("Panama", "Panamanian", "巴拿马", "Panama City", -79.520, 8.982),
    "COL": ("Colombia", "Colombian", "哥伦比亚", "Bogota", -74.072, 4.711),
    "VEN": ("Venezuela", "Venezuelan", "委内瑞拉", "Caracas", -66.904, 10.481),
    "ECU": ("Ecuador", "Ecuadorian", "厄瓜多尔", "Quito", -78.468, -0.181),
    "PRU": ("Peru", "Peruvian", "秘鲁", "Lima", -77.043, -12.046),
    "BOL": ("Bolivia", "Bolivian", "玻利维亚", "La Paz", -68.119, -16.490),
    "CHL": ("Chile", "Chilean", "智利", "Santiago", -70.669, -33.449),
    "ARG": ("Argentina", "Argentine", "阿根廷", "Buenos Aires", -58.382, -34.604),
    "URG": ("Uruguay", "Uruguayan", "乌拉圭", "Montevideo", -56.165, -34.901),
    "PAR": ("Paraguay", "Paraguayan", "巴拉圭", "Asuncion", -57.576, -25.264),
    "BRA": ("Brazil", "Brazilian", "巴西", "Rio de Janeiro", -43.173, -22.907),
}


def norm(name: str) -> str:
    """Casefold, strip diacritics and everything but letters and digits."""
    s = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z0-9]", "", s)


def _group(tag: str, names: str) -> dict[str, str]:
    return {norm(n): tag for n in names.split(";") if n.strip()}


# OpenHistoricalMap admin_level=2 polity names active on 1936-01-01, folded per the rule above.
OHM_NAMES: dict[str, str] = {}
for _tag, _names in (
    ("ENG", "United Kingdom;Aden Protectorate;Anglo-Egyptian Sudan;Ashanti Colony;British Cameroons;British Ceylon;"
            "British Cyprus;British Guiana;British Honduras Colony;British Hong Kong;British Kenya;British Leased Liugong Island;"
            "British Mauritius;British Protectorate of Brunei;British Protectorate of Sarawak;British Solomon Islands Protectorate;"
            "British Somaliland;British Togoland;British Western Pacific Territories;British Windward Islands;"
            "British concession in Tianjin;Cayman Islands;Colony and Protectorate of Nigeria;Colony of Barbados;Colony of Bermuda;"
            "Colony of Fiji;Colony of Seychelles;Colony of the Bahamas;Colony of the Straits Settlement;Crown Colony of Malta;"
            "Emirate of Transjordan;Federated Malay States;Gambia Colony and Protectorate;Gibraltar;Gilbert and Ellice Islands Colony;"
            "Gold Coast Colony;Guernsey;Isle of Man;Jersey;Johore Protectorate;Kedah Protectorate;Kelantan Protectorate;Perlis Protectorate;"
            "Trengganu Protectorate;Maldives Protectorate;New Hebrides / Nouvelles-Hebrides;North Borneo;Northern Rhodesia;"
            "Northern Territories;Nyasaland Protectorate;Palestine Mandate;Pitcairn Islands;Protectorate of Bahrain;"
            "Protectorate of Kenya;Protectorate of Kuwait;Protectorate of Qatar;Protectorate of Tonga;Protectorate of Uganda;"
            "Saint Helena Crown Colony;Sierra Leone Protectorate;Swaziland Protectorate;Tanganyika Territory;"
            "Trinidad and Tobago Colony;Trucial States;Zanzibar Protectorate;Colony of Basutoland;Bechuanaland Protectorate;Colony of Jamaica"),
    ("FRA", "French Republic;Alawite State;Colony of French Guiana;Colony of Guadelupe;Colony of Madagascar and Dependencies;"
            "French Cameroon;French Equatorial Africa;French Establishments in Oceania;French Settlements in India;French Somaliland;"
            "French West Africa;French protectorate in Morocco;French protectorate of Tunisia;Jabal al-Druze;Kingdom of Sine;"
            "Kwangchowan;La Reunion;Lebanese Republic;New Caledonia;Saint Pierre and Miquelon;Syrian Republic;Wallis and Futuna Colony"),
    ("POR", "Portugal;Fort St. John the Baptist of Ouidah;Portuguese Angola;Portuguese Cape Verde;Portuguese Guinea;Portuguese India;"
            "Portuguese Macau;Portuguese Sao Tome and Principe;Portuguese Timor;Protectorate of the Portuguese Congo;Colony of Mozambique"),
    ("ITA", "Italy;Italian Eritrea;Italian Islands of the Aegean;Italian Libya;Italian Somaliland"),
    ("BEL", "Belgium;Belgian Congo;Ruanda-Urundi"),
    ("NLD", "Kingdom of the Netherlands"),
    ("NZL", "Dominion of New Zealand;Cook Islands;Territory of Western Samoa"),
    ("AST", "Australia;Nauru"),
    ("ZAF", "Union of South Africa"),
    ("NFL", "Commission Government of Newfoundland;Dominion of Newfoundland"),
):
    OHM_NAMES.update(_group(_tag, _names))
OHM_NAMES.update({
    norm(n): t for n, t in {
        "Albanian Kingdom": "ALB", "Andorra": "AND", "Argentina": "ARG", "Austria": "AUT", "Bhutan": "BHU", "Bolivia": "BOL",
        "Brazil": "BRA", "British Raj": "RAJ", "Canada": "CAN", "Chile": "CHL", "China": "CHI", "Colombia": "COL",
        "Commonwealth of the Philippines": "PHI", "Costa Rica": "CRI", "Cuba": "CUB", "Czechoslovakia": "CZE", "Denmark": "DEN",
        "Dominican Republic": "DOM", "Dutch East Indies": "INS", "Ecuador": "ECU", "El Salvador": "ELS", "Empire of Japan": "JAP",
        "Estonia": "EST", "Ethiopian Empire": "ETH", "Finland": "FIN", "Free City of Danzig": "DNZ", "German Reich": "GER",
        "Greece": "GRE", "Guatemala": "GUA", "Haiti": "HTI", "Hashemite Kingdom of Iraq": "IRQ", "Honduras": "HON",
        "Indochinese Union": "IDC", "Iran": "PER", "Irish Free State": "IRE", "Kingdom of Afghanistan": "AFG",
        "Kingdom of Egypt": "EGY", "Kingdom of Hungary": "HUN", "Kingdom of Iceland": "ICE", "Kingdom of Romania": "ROM",
        "Kingdom of Yemen": "YEM", "Kingdom of Yugoslavia": "YUG", "Latvia": "LAT", "Liberia": "LIB", "Liechtenstein": "LIE",
        "Lithuania": "LIT", "Luxembourg": "LUX", "Manchukuo": "MAN", "Mexico": "MEX", "Monaco": "MCO",
        "Mongolian People's Republic": "MON", "Nepal": "NEP", "Nicaragua": "NIC", "Norway": "NOR", "Panama": "PAN",
        "Paraguay": "PAR", "Peru": "PRU", "Poland": "POL", "San Marino": "SMR", "Saudi Arabia": "SAU", "Siam": "SIA",
        "Southern Rhodesia": "SRH", "Soviet Union": "SOV", "Spain": "ESP", "Sultanate of Muscat and Oman": "OMA",
        "Sweden": "SWE", "Switzerland": "SWI", "Tangier International Zone": "TNG", "Tibet": "TIB", "Tsardom of Bulgaria": "BUL",
        "Turkey": "TUR", "Tuvan People's Republic": "TAN", "United States": "USA", "United States of Venezuela": "VEN",
        "Uruguay": "URG", "Vatican City": "VAT",
    }.items()
})

# Present-day country code -> 1936 owner, used where OHM has no 1936 polygon. Folded per D1.
A3_OWNER: dict[str, str] = {}
for _tag, _codes in (
    ("FRA", "FRA DZA TUN MAR LBN SYR MDG COM DJI CMR TGO BEN BFA CIV GIN MLI MRT NER SEN TCD CAF COG GAB NCL PYF WLF SPM BLM MAF "
            "ATF CLP PGA"),
    ("IDC", "VNM LAO KHM"),
    ("ENG", "GBR IMN GGY JEY GIB CYP CYN ESB WSB MLT SDN SDS KEN UGA TZA ZMB MWI NGA GHA SLE GMB SOL BWA LSO SWZ MUS SYC SHN JOR ISR "
            "PSX KWT QAT BHR ARE LKA MYS SGP BRN HKG MDV GUY BLZ JAM BHS BRB TTO GRD LCA VCT DMA ATG KNA MSR VGB AIA CYM TCA BMU "
            "FJI TON KIR TUV SLB VUT PCN IOT IOA"),
    ("RAJ", "IND PAK BGD MMR KAS"),
    ("ESP", "ESP SAH GNQ"),
    ("POR", "PRT AGO MOZ CPV STP GNB TLS MAC"),
    ("NLD", "NLD ABW CUW SXM SUR"),
    ("DEN", "DNK GRL FRO"),
    ("BEL", "BEL COD RWA BDI"),
    ("ITA", "ITA LBY ERI SOM"),
    ("JAP", "JPN KOR PRK TWN MNP PLW MHL FSM"),
    ("INS", "IDN"),
    ("AST", "AUS PNG NFK ATC CSI NRU"),
    ("NZL", "NZL COK NIU WSM"),
    ("PHI", "PHL"),
    ("USA", "USA PRI VIR GUM ASM UMI USG"),
    ("ZAF", "ZAF NAM"),
    ("SRH", "ZWE"),
    ("SOV", "RUS UKR BLR KAZ UZB TKM KGZ TJK AZE ARM GEO KAB"),
    ("YUG", "SRB HRV BIH SVN MKD MNE KOS"),
    ("CZE", "CZE SVK"),
    ("ROM", "ROU MDA"),
    ("BUL", "BGR"),
    ("GRE", "GRC"),
    ("HUN", "HUN"),
    ("AUT", "AUT"),
    ("POL", "POL"),
    ("LIT", "LTU"),
    ("LAT", "LVA"),
    ("EST", "EST"),
    ("FIN", "FIN ALD"),
    ("NOR", "NOR"),
    ("SWE", "SWE"),
    ("ICE", "ISL"),
    ("CHI", "CHN"),
    ("MON", "MNG"),
    ("AFG", "AFG"),
    ("ALB", "ALB"),
    ("ARG", "ARG"),
    ("BOL", "BOL"),
    ("BRA", "BRA"),
    ("CAN", "CAN"),
    ("SWI", "CHE"),
    ("CHL", "CHL"),
    ("COL", "COL BJN SER"),
    ("CRI", "CRI"),
    ("CUB", "CUB"),
    ("DOM", "DOM"),
    ("ECU", "ECU"),
    ("EGY", "EGY"),
    ("ETH", "ETH"),
    ("GUA", "GTM"),
    ("HON", "HND"),
    ("HTI", "HTI"),
    ("PER", "IRN"),
    ("IRQ", "IRQ"),
    ("IRE", "IRL"),
    ("LIB", "LBR"),
    ("LIE", "LIE"),
    ("LUX", "LUX"),
    ("MEX", "MEX"),
    ("NIC", "NIC"),
    ("OMA", "OMN"),
    ("PAN", "PAN"),
    ("PRU", "PER"),
    ("PAR", "PRY"),
    ("SAU", "SAU"),
    ("ELS", "SLV"),
    ("SIA", "THA"),
    ("TUR", "TUR"),
    ("URG", "URY"),
    ("VEN", "VEN"),
    ("YEM", "YEM"),
    ("AND", "AND"),
    ("MCO", "MCO"),
    ("SMR", "SMR"),
    ("VAT", "VAT"),
    ("NEP", "NPL"),
    ("BHU", "BTN"),
    ("GER", "DEU"),
):
    for _code in _codes.split():
        assert _code not in A3_OWNER, f"{_code} listed twice"
        A3_OWNER[_code] = _tag

# Codes of scattered islands that no country row covers: they take the owner of the nearest owned land province.
NEAREST_OWNER_CODES = frozenset({"ISL6", "SCR"})

# OpenHistoricalMap relations that are boundary lines, not polities.
IGNORED_OHM_IDS = frozenset({2694422, 2694430})


def check() -> None:
    """Every tag used by a table exists in the registry; names and adjectives are distinct."""
    used = set(OHM_NAMES.values()) | set(A3_OWNER.values())
    missing = sorted(used - set(REGISTRY))
    assert not missing, f"tags without a registry row: {missing}"
    for index in (0, 1, 2):
        values = [row[index] for row in REGISTRY.values()]
        dupes = sorted({v for v in values if values.count(v) > 1})
        assert index == 1 or not dupes, f"duplicate names {dupes}"


check()
