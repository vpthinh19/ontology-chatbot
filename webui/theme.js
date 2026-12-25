// Giao diện sáng/tối, dùng chung cho hai trang. Chưa chọn thì theo máy (base.css); lựa chọn lưu trong
// localStorage khi trình duyệt cho phép.
const KEY = "themeColor";
const VALUES = { light: "light_mode", dark: "dark_mode" };
const root = document.documentElement;
const systemLight = window.matchMedia("(prefers-color-scheme: light)");

const saved = () => {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
};

export const isLight = () => (root.dataset.theme ? root.dataset.theme === "light" : systemLight.matches);

export const applySavedTheme = () => {
  const theme = Object.keys(VALUES).find((name) => VALUES[name] === saved());
  if (theme) root.dataset.theme = theme;
};

export const toggleTheme = () => {
  const theme = isLight() ? "dark" : "light";
  root.dataset.theme = theme;
  try {
    localStorage.setItem(KEY, VALUES[theme]);
  } catch {
    // Không lưu được thì chỉ đổi cho lần mở trang này.
  }
};

// Máy đổi sáng/tối trong lúc trang đang mở.
export const onSystemThemeChange = (listener) => systemLight.addEventListener("change", listener);
