// Holds one real POST /server response in the disposable loopback proof process.
// The production JWT middleware, handler, validation and storage still run unchanged.
package main

import (
	"net/http"
	"net/http/httptest"
	"sync"
	"time"

	"github.com/labstack/echo/v4"
)

type setupHeldResponse struct {
	Status   int `json:"status"`
	Requests int `json:"requests"`
}

func registerProvisioningProof(e *echo.Echo) {
	var lock sync.Mutex
	armed := false
	used := false
	requests := 0
	started := make(chan setupHeldResponse, 1)
	release := make(chan struct{})
	var releaseOnce sync.Once

	e.Pre(func(next echo.HandlerFunc) echo.HandlerFunc {
		return func(c echo.Context) error {
			if c.Request().Method != http.MethodPost || c.Request().URL.Path != "/server" {
				return next(c)
			}
			lock.Lock()
			requests++
			count := requests
			hold := armed
			armed = false
			lock.Unlock()
			if !hold {
				return next(c)
			}
			original := c.Response().Writer
			recorder := httptest.NewRecorder()
			c.Response().Writer = recorder
			defer func() { c.Response().Writer = original }()
			if err := next(c); err != nil {
				c.Error(err)
			}
			started <- setupHeldResponse{Status: recorder.Code, Requests: count}
			timer := time.NewTimer(30 * time.Second)
			defer timer.Stop()
			select {
			case <-release:
			case <-c.Request().Context().Done():
				return nil
			case <-timer.C:
				return nil
			}
			for name, values := range recorder.Header() {
				original.Header()[name] = append([]string(nil), values...)
			}
			original.WriteHeader(recorder.Code)
			_, err := original.Write(recorder.Body.Bytes())
			return err
		}
	})
	e.POST("/__proof/setup-hold", func(c echo.Context) error {
		lock.Lock()
		defer lock.Unlock()
		if used {
			return c.NoContent(http.StatusConflict)
		}
		used, armed = true, true
		return c.NoContent(http.StatusNoContent)
	})
	e.GET("/__proof/setup-hold", func(c echo.Context) error {
		timer := time.NewTimer(30 * time.Second)
		defer timer.Stop()
		select {
		case observed := <-started:
			return c.JSON(http.StatusOK, observed)
		case <-c.Request().Context().Done():
			return nil
		case <-timer.C:
			return c.NoContent(http.StatusGatewayTimeout)
		}
	})
	e.POST("/__proof/setup-release", func(c echo.Context) error {
		releaseOnce.Do(func() { close(release) })
		return c.NoContent(http.StatusNoContent)
	})
}
