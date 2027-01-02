# Frontend image (K06-01, D2): the SvelteKit static build served by nginx on 8080
# as uid 101, non-root. Node only exists in the build stage.
FROM node:26-alpine AS build
WORKDIR /app
COPY package.json package-lock.json .npmrc ./
RUN npm ci
COPY . .
RUN npm run build

# Alpine's own nginx package, not the nginx-unprivileged image: apk upgrade (weekly,
# APK_REFRESH) then patches nginx itself. The nginx.org package in nginx-unprivileged
# is only fixed when that image is rebuilt (K06-01 evidence). Floating minor tag on
# purpose, like carnetdecuisine: the weekly rebuild pulls its fixes.
FROM alpine:3.23
# APK_REFRESH (a date, set by CI) busts the cache of this layer only, so the weekly
# rebuild installs Alpine security fixes.
ARG APK_REFRESH=""
RUN echo "apk refresh: ${APK_REFRESH}" \
    && apk upgrade --no-cache \
    && apk add --no-cache nginx \
    && rm -rf /etc/nginx/http.d
COPY nginx.conf /etc/nginx/nginx.conf
COPY --from=build /app/build /usr/share/nginx/html
# Numeric user (Alpine's nginx user and group), so runAsNonRoot can verify it. nginx writes only under /tmp: the
# root filesystem can be read-only.
USER 101:102
EXPOSE 8080
# -e: the error log before nginx.conf is read (the compiled-in path is not writable).
CMD ["nginx", "-e", "/dev/stderr", "-g", "daemon off;"]
ARG GIT_SHA=""
LABEL org.opencontainers.image.source="https://github.com/Hoega/Zugzwang" \
    org.opencontainers.image.revision="${GIT_SHA}" \
    org.opencontainers.image.description="Zugzwang frontend (SvelteKit static build on nginx)"
